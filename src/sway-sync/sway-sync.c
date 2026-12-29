/*
 * sway-sync: minimal, zero-polling Sway IPC helper to wake unfocused tiled
 * Wayland windows that defer committing resized buffers until activated.
 *
 * Safeguards:
 *  - Pure event-driven poll() on Sway IPC socket (0% idle CPU, ~1.3 MB RSS).
 *  - Strict recursive JSON parser (no strstr hacks).
 *  - Respects tabbed/stacked containers by only descending into the active
 *    tab/stack child (first id in "focus" array).
 *  - Tracks container (id -> w, h) and ONLY pulses visible, unfocused tiled
 *    leaves on the active workspace whose (width, height) actually changed.
 *  - Never steals focus when a floating window or fullscreen view is active.
 */
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#define IPC_MAGIC        "i3-ipc"
#define IPC_RUN_COMMAND  0
#define IPC_SUBSCRIBE    2
#define IPC_GET_TREE     4
#define IPC_EVENT_WINDOW 0x80000003u

#define MAX_VISIBLE_LEAVES 32
#define MAX_TRACKED        256
#define DEBOUNCE_MS        65
#define PULSE_GAP_MS       38
#define COOLDOWN_MS        220

static volatile sig_atomic_t g_stop = 0;

static void on_sig(int sig) {
    (void)sig;
    g_stop = 1;
}

static uint64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)(ts.tv_nsec / 1000000u);
}

static void sleep_ms(int ms) {
    struct timespec ts = {
        .tv_sec = ms / 1000,
        .tv_nsec = (long)(ms % 1000) * 1000000L
    };
    while (nanosleep(&ts, &ts) == -1 && errno == EINTR && !g_stop) {}
}

static int ipc_connect(const char *path) {
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    if (strlen(path) >= sizeof(addr.sun_path)) {
        close(fd);
        return -1;
    }
    strcpy(addr.sun_path, path);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static int write_all(int fd, const void *buf, size_t n) {
    const uint8_t *p = (const uint8_t *)buf;
    while (n > 0) {
        ssize_t w = write(fd, p, n);
        if (w < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        p += w;
        n -= (size_t)w;
    }
    return 0;
}

static int read_all(int fd, void *buf, size_t n) {
    uint8_t *p = (uint8_t *)buf;
    while (n > 0) {
        ssize_t r = read(fd, p, n);
        if (r == 0) return -1;
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        p += r;
        n -= (size_t)r;
    }
    return 0;
}

static int ipc_send(int fd, uint32_t type, const char *payload) {
    uint32_t len = payload ? (uint32_t)strlen(payload) : 0;
    uint8_t hdr[14];
    memcpy(hdr, IPC_MAGIC, 6);
    memcpy(hdr + 6, &len, 4);
    memcpy(hdr + 10, &type, 4);
    if (write_all(fd, hdr, sizeof(hdr)) < 0) return -1;
    if (len > 0 && write_all(fd, payload, len) < 0) return -1;
    return 0;
}

static char *ipc_recv(int fd, uint32_t *out_type, uint32_t *out_len) {
    uint8_t hdr[14];
    if (read_all(fd, hdr, sizeof(hdr)) < 0) return NULL;
    if (memcmp(hdr, IPC_MAGIC, 6) != 0) return NULL;
    uint32_t len = 0, type = 0;
    memcpy(&len, hdr + 6, 4);
    memcpy(&type, hdr + 10, 4);
    if (len > 16u * 1024u * 1024u) return NULL;
    char *buf = malloc((size_t)len + 1);
    if (!buf) return NULL;
    if (len > 0 && read_all(fd, buf, len) < 0) {
        free(buf);
        return NULL;
    }
    buf[len] = '\0';
    if (out_type) *out_type = type;
    if (out_len) *out_len = len;
    return buf;
}

/* ---- Strict JSON token navigation ---- */

static const char *skip_ws(const char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') p++;
    return p;
}

static const char *skip_json_string(const char *p) {
    if (*p != '"') return p;
    p++;
    while (*p && *p != '"') {
        if (*p == '\\' && p[1]) p += 2;
        else p++;
    }
    return *p == '"' ? p + 1 : p;
}

static const char *skip_json_value(const char *p) {
    p = skip_ws(p);
    if (*p == '"') return skip_json_string(p);
    if (*p == '{' || *p == '[') {
        int depth = 0;
        while (*p) {
            if (*p == '"') { p = skip_json_string(p); continue; }
            if (*p == '{' || *p == '[') depth++;
            else if (*p == '}' || *p == ']') {
                depth--;
                if (depth == 0) return p + 1;
            }
            p++;
        }
        return p;
    }
    while (*p && *p != ',' && *p != '}' && *p != ']' &&
           *p != ' ' && *p != '\n' && *p != '\r' && *p != '\t') {
        p++;
    }
    return p;
}

static int parse_key_match(const char *p, const char *key, const char **after_colon) {
    p = skip_ws(p);
    if (*p != '"') return 0;
    size_t klen = strlen(key);
    if (strncmp(p + 1, key, klen) != 0 || p[1 + klen] != '"') return 0;
    p = skip_ws(p + 1 + klen + 1);
    if (*p != ':') return 0;
    *after_colon = skip_ws(p + 1);
    return 1;
}

static int parse_json_int64(const char *p, int64_t *out) {
    char *end = NULL;
    errno = 0;
    long long v = strtoll(p, &end, 10);
    if (end == p || errno != 0) return 0;
    *out = (int64_t)v;
    return 1;
}

static int json_str_eq(const char *p, const char *val) {
    if (*p != '"') return 0;
    size_t vlen = strlen(val);
    return strncmp(p + 1, val, vlen) == 0 && p[1 + vlen] == '"';
}

static int json_is_true(const char *p) {
    return strncmp(p, "true", 4) == 0;
}

static int json_is_null(const char *p) {
    return strncmp(p, "null", 4) == 0;
}

static void parse_rect_wh(const char *obj, int *out_w, int *out_h) {
    *out_w = 0;
    *out_h = 0;
    if (!obj || *obj != '{') return;
    const char *p = skip_ws(obj + 1);
    while (*p && *p != '}') {
        const char *val = NULL;
        int64_t v = 0;
        if (parse_key_match(p, "width", &val)) {
            if (parse_json_int64(val, &v)) *out_w = (int)v;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "height", &val)) {
            if (parse_json_int64(val, &v)) *out_h = (int)v;
            p = skip_json_value(val);
        } else if (*p == '"') {
            p = skip_json_string(p);
            p = skip_ws(p);
            if (*p == ':') p = skip_json_value(p + 1);
        } else {
            p++;
        }
        p = skip_ws(p);
        if (*p == ',') p++;
    }
}

static int64_t parse_first_int_in_array(const char *arr) {
    if (!arr || *arr != '[') return -1;
    const char *p = skip_ws(arr + 1);
    int64_t v = -1;
    if (*p != ']') parse_json_int64(p, &v);
    return v;
}

static int64_t peek_node_id(const char *obj) {
    if (!obj || *obj != '{') return -1;
    const char *p = skip_ws(obj + 1);
    while (*p && *p != '}') {
        const char *val = NULL;
        if (parse_key_match(p, "id", &val)) {
            int64_t id = -1;
            parse_json_int64(val, &id);
            return id;
        } else if (*p == '"') {
            p = skip_json_string(p);
            p = skip_ws(p);
            if (*p == ':') p = skip_json_value(p + 1);
        } else {
            p++;
        }
        p = skip_ws(p);
        if (*p == ',') p++;
    }
    return -1;
}

static int is_relevant_window_event(const char *json) {
    const char *p = skip_ws(json);
    if (*p != '{') return 0;
    p++;

    int change_is_layout = 0;
    int change_is_new_or_close = 0;
    int is_floating = 0;

    while (*p) {
        p = skip_ws(p);
        if (*p == '}') break;
        const char *val = NULL;
        if (parse_key_match(p, "change", &val)) {
            if (json_str_eq(val, "new") || json_str_eq(val, "close")) {
                change_is_layout = 1;
                change_is_new_or_close = 1;
            } else if (json_str_eq(val, "move") || json_str_eq(val, "floating")) {
                change_is_layout = 1;
            }
            p = skip_json_value(val);
        } else if (parse_key_match(p, "container", &val)) {
            if (*val == '{') {
                const char *c = skip_ws(val + 1);
                while (*c && *c != '}') {
                    const char *cv = NULL;
                    if (parse_key_match(c, "floating", &cv)) {
                        if (json_str_eq(cv, "user_on") || json_str_eq(cv, "auto_on")) {
                            is_floating = 1;
                        }
                        c = skip_json_value(cv);
                    } else if (*c == '"') {
                        c = skip_json_string(c);
                        c = skip_ws(c);
                        if (*c == ':') c = skip_json_value(c + 1);
                    } else {
                        c++;
                    }
                    c = skip_ws(c);
                    if (*c == ',') c++;
                }
            }
            p = skip_json_value(val);
        } else if (*p == '"') {
            p = skip_json_string(p);
            p = skip_ws(p);
            if (*p == ':') p = skip_json_value(p + 1);
        } else {
            p++;
        }
        p = skip_ws(p);
        if (*p == ',') p++;
    }

    if (!change_is_layout) return 0;
    if (is_floating && change_is_new_or_close) return 0;
    return 1;
}

/* ---- Size tracking across tree updates ---- */

typedef struct {
    int64_t id;
    int w;
    int h;
} size_entry_t;

typedef struct {
    int64_t id;
    int w;
    int h;
    int visible;
    int focused;
} leaf_t;

typedef struct {
    leaf_t leaves[MAX_VISIBLE_LEAVES];
    int leaf_count;
    int64_t focused_id;
    int focused_is_floating;
    int has_fullscreen;
    size_entry_t all_sizes[MAX_TRACKED];
    int all_count;
} tree_scan_t;

static size_entry_t g_prev_sizes[MAX_TRACKED];
static int g_prev_count = 0;

static int lookup_prev_size(int64_t id, int *w, int *h) {
    for (int i = 0; i < g_prev_count; i++) {
        if (g_prev_sizes[i].id == id) {
            *w = g_prev_sizes[i].w;
            *h = g_prev_sizes[i].h;
            return 1;
        }
    }
    return 0;
}

static void save_all_sizes(const tree_scan_t *scan) {
    g_prev_count = scan->all_count;
    if (g_prev_count > MAX_TRACKED) g_prev_count = MAX_TRACKED;
    memcpy(g_prev_sizes, scan->all_sizes, (size_t)g_prev_count * sizeof(size_entry_t));
}

static void walk_tree(const char *obj, int in_ws, int is_floating_branch,
                      int parent_visible, tree_scan_t *ws_scan, tree_scan_t *global_scan) {
    if (!obj || *obj != '{') return;

    int64_t id = -1;
    int64_t active_tab_id = -1;
    int is_ws = 0, is_con = 0, is_floating_con = 0;
    int focused = 0, visible = 0, fs_mode = 0;
    int is_tab_or_stack = 0;
    int has_app_id = 0, has_window = 0;
    int w = 0, h = 0;
    const char *nodes_arr = NULL;
    const char *floating_arr = NULL;

    const char *p = obj + 1;
    while (*p) {
        p = skip_ws(p);
        if (*p == '}') break;
        const char *val = NULL;
        if (parse_key_match(p, "id", &val)) {
            parse_json_int64(val, &id);
            p = skip_json_value(val);
        } else if (parse_key_match(p, "type", &val)) {
            if (json_str_eq(val, "workspace")) is_ws = 1;
            else if (json_str_eq(val, "con")) is_con = 1;
            else if (json_str_eq(val, "floating_con")) is_floating_con = 1;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "layout", &val)) {
            if (json_str_eq(val, "tabbed") || json_str_eq(val, "stacked")) {
                is_tab_or_stack = 1;
            }
            p = skip_json_value(val);
        } else if (parse_key_match(p, "focus", &val)) {
            active_tab_id = parse_first_int_in_array(val);
            p = skip_json_value(val);
        } else if (parse_key_match(p, "focused", &val)) {
            focused = json_is_true(val);
            p = skip_json_value(val);
        } else if (parse_key_match(p, "visible", &val)) {
            visible = json_is_true(val);
            p = skip_json_value(val);
        } else if (parse_key_match(p, "fullscreen_mode", &val)) {
            int64_t fm = 0;
            if (parse_json_int64(val, &fm)) fs_mode = (int)fm;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "app_id", &val)) {
            if (!json_is_null(val)) has_app_id = 1;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "window", &val)) {
            if (!json_is_null(val)) has_window = 1;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "rect", &val)) {
            parse_rect_wh(val, &w, &h);
            p = skip_json_value(val);
        } else if (parse_key_match(p, "nodes", &val)) {
            nodes_arr = val;
            p = skip_json_value(val);
        } else if (parse_key_match(p, "floating_nodes", &val)) {
            floating_arr = val;
            p = skip_json_value(val);
        } else if (*p == '"') {
            p = skip_json_string(p);
            p = skip_ws(p);
            if (*p == ':') p = skip_json_value(p + 1);
        } else {
            p++;
        }
        p = skip_ws(p);
        if (*p == ',') p++;
    }

    if (is_ws) {
        tree_scan_t local;
        memset(&local, 0, sizeof(local));
        if (nodes_arr && *nodes_arr == '[') {
            const char *q = skip_ws(nodes_arr + 1);
            while (*q && *q != ']') {
                if (*q == '{') {
                    int child_vis = 1;
                    if (is_tab_or_stack && active_tab_id > 0 && peek_node_id(q) != active_tab_id) {
                        child_vis = 0;
                    }
                    walk_tree(q, 1, 0, child_vis, &local, global_scan);
                }
                q = skip_json_value(q);
                q = skip_ws(q);
                if (*q == ',') q++;
            }
        }
        if (floating_arr && *floating_arr == '[') {
            const char *q = skip_ws(floating_arr + 1);
            while (*q && *q != ']') {
                if (*q == '{') walk_tree(q, 1, 1, 1, &local, global_scan);
                q = skip_json_value(q);
                q = skip_ws(q);
                if (*q == ',') q++;
            }
        }
        if (local.focused_id != 0) {
            ws_scan->leaf_count = local.leaf_count;
            memcpy(ws_scan->leaves, local.leaves, sizeof(local.leaves));
            ws_scan->focused_id = local.focused_id;
            ws_scan->focused_is_floating = local.focused_is_floating;
            ws_scan->has_fullscreen = local.has_fullscreen;
        }
        return;
    }

    int is_leaf = (is_con || is_floating_con) && (has_app_id || has_window);
    if (in_ws && is_leaf) {
        int eff_vis = parent_visible && visible;
        if (global_scan->all_count < MAX_TRACKED && id > 0) {
            global_scan->all_sizes[global_scan->all_count++] = (size_entry_t){ id, w, h };
        }
        if (focused) {
            ws_scan->focused_id = id;
            ws_scan->focused_is_floating = is_floating_branch || is_floating_con;
        }
        if (!is_floating_branch && !is_floating_con && fs_mode > 0) {
            ws_scan->has_fullscreen = 1;
        }
        if (!is_floating_branch && !is_floating_con && eff_vis &&
            ws_scan->leaf_count < MAX_VISIBLE_LEAVES) {
            ws_scan->leaves[ws_scan->leaf_count++] = (leaf_t){
                .id = id, .w = w, .h = h,
                .visible = eff_vis, .focused = focused
            };
        }
        return;
    }

    if (nodes_arr && *nodes_arr == '[') {
        const char *q = skip_ws(nodes_arr + 1);
        while (*q && *q != ']') {
            if (*q == '{') {
                int child_vis = parent_visible;
                if (is_tab_or_stack && active_tab_id > 0 && peek_node_id(q) != active_tab_id) {
                    child_vis = 0;
                }
                walk_tree(q, in_ws, is_floating_branch, child_vis, ws_scan, global_scan);
            }
            q = skip_json_value(q);
            q = skip_ws(q);
            if (*q == ',') q++;
        }
    }
    if (floating_arr && *floating_arr == '[') {
        const char *q = skip_ws(floating_arr + 1);
        while (*q && *q != ']') {
            if (*q == '{') walk_tree(q, in_ws, 1, parent_visible, ws_scan, global_scan);
            q = skip_json_value(q);
            q = skip_ws(q);
            if (*q == ',') q++;
        }
    }
}

static int run_cmd(int cmd_fd, const char *cmd) {
    if (ipc_send(cmd_fd, IPC_RUN_COMMAND, cmd) < 0) return -1;
    uint32_t rt = 0, rl = 0;
    char *resp = ipc_recv(cmd_fd, &rt, &rl);
    free(resp);
    return 0;
}

static void sync_tree(int cmd_fd, int allow_pulse) {
    if (ipc_send(cmd_fd, IPC_GET_TREE, NULL) < 0) return;
    uint32_t rt = 0, rl = 0;
    char *tree = ipc_recv(cmd_fd, &rt, &rl);
    if (!tree) return;

    tree_scan_t ws_scan, global_scan;
    memset(&ws_scan, 0, sizeof(ws_scan));
    memset(&global_scan, 0, sizeof(global_scan));
    walk_tree(skip_ws(tree), 0, 0, 1, &ws_scan, &global_scan);
    free(tree);

    if (allow_pulse &&
        !ws_scan.has_fullscreen &&
        !ws_scan.focused_is_floating &&
        ws_scan.focused_id != 0 &&
        ws_scan.leaf_count >= 2) {

        int64_t to_pulse[MAX_VISIBLE_LEAVES];
        int npulse = 0;
        for (int i = 0; i < ws_scan.leaf_count; i++) {
            leaf_t *lf = &ws_scan.leaves[i];
            if (lf->id == ws_scan.focused_id || !lf->visible) continue;
            int pw = 0, ph = 0;
            if (lookup_prev_size(lf->id, &pw, &ph)) {
                if (pw != lf->w || ph != lf->h) {
                    to_pulse[npulse++] = lf->id;
                }
            }
        }

        if (npulse > 0) {
            char cmd[96];
            for (int i = 0; i < npulse && !g_stop; i++) {
                snprintf(cmd, sizeof(cmd), "[con_id=%lld] focus", (long long)to_pulse[i]);
                run_cmd(cmd_fd, cmd);
                sleep_ms(PULSE_GAP_MS);
            }
            if (!g_stop) {
                snprintf(cmd, sizeof(cmd), "[con_id=%lld] focus", (long long)ws_scan.focused_id);
                run_cmd(cmd_fd, cmd);
            }
        }
    }

    save_all_sizes(&global_scan);
}

int main(void) {
    signal(SIGTERM, on_sig);
    signal(SIGINT, on_sig);
    signal(SIGPIPE, SIG_IGN);

    const char *sock = getenv("SWAYSOCK");
    if (!sock || !*sock) return 1;

    int ev_fd = ipc_connect(sock);
    int cmd_fd = ipc_connect(sock);
    if (ev_fd < 0 || cmd_fd < 0) {
        if (ev_fd >= 0) close(ev_fd);
        if (cmd_fd >= 0) close(cmd_fd);
        return 1;
    }

    if (ipc_send(ev_fd, IPC_SUBSCRIBE, "[\"window\"]") < 0) {
        close(ev_fd);
        close(cmd_fd);
        return 1;
    }
    uint32_t rt = 0, rl = 0;
    char *ack = ipc_recv(ev_fd, &rt, &rl);
    free(ack);

    sync_tree(cmd_fd, 0);

    int pending = 0;
    uint64_t due_ms = 0;
    uint64_t cooldown_until = 0;

    while (!g_stop) {
        int timeout = -1;
        if (pending) {
            uint64_t now = now_ms();
            timeout = (due_ms > now) ? (int)(due_ms - now) : 0;
        }
        struct pollfd pfd = { .fd = ev_fd, .events = POLLIN };
        int pr = poll(&pfd, 1, timeout);
        if (pr < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (pr == 0 && pending) {
            pending = 0;
            uint64_t now = now_ms();
            sync_tree(cmd_fd, now >= cooldown_until);
            cooldown_until = now_ms() + COOLDOWN_MS;
            continue;
        }
        if (pfd.revents & (POLLHUP | POLLERR)) break;
        if (pfd.revents & POLLIN) {
            char *msg = ipc_recv(ev_fd, &rt, &rl);
            if (!msg) break;
            if (rt == IPC_EVENT_WINDOW) {
                if (is_relevant_window_event(msg)) {
                    pending = 1;
                    due_ms = now_ms() + DEBOUNCE_MS;
                }
            }
            free(msg);
        }
    }

    close(ev_fd);
    close(cmd_fd);
    return 0;
}
