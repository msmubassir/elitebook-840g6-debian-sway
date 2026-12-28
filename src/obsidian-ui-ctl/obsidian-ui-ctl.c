#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/un.h>
#include <unistd.h>

static int try_send(const char *sock_path, const char *cmd) {
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) {
        return -1;
    }

    struct timeval tv;
    tv.tv_sec = 0;
    tv.tv_usec = 500000;
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;

    size_t path_len = strlen(sock_path);
    if (path_len >= sizeof(addr.sun_path)) {
        close(fd);
        return -1;
    }
    memcpy(addr.sun_path, sock_path, path_len + 1);

    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        close(fd);
        return -1;
    }

    char buf[128];
    int n = snprintf(buf, sizeof(buf), "%s\n", cmd);
    if (n <= 0 || (size_t)n >= sizeof(buf)) {
        close(fd);
        return -1;
    }

    size_t sent = 0;
    while (sent < (size_t)n) {
        ssize_t w = write(fd, buf + sent, (size_t)n - sent);
        if (w <= 0) {
            close(fd);
            return -1;
        }
        sent += (size_t)w;
    }

    char ack[16];
    (void)read(fd, ack, sizeof(ack));
    close(fd);
    return 0;
}

int main(int argc, char **argv) {
    const char *cmd = (argc > 1 && argv[1][0] != '\0') ? argv[1] : "launcher";
    const char *runtime_dir = getenv("XDG_RUNTIME_DIR");
    const char *home = getenv("HOME");
    char runtime_fallback[64];

    if (!home || home[0] == '\0') {
        fprintf(stderr, "obsidian-ui-ctl: HOME is not set\n");
        return 1;
    }

    if (!runtime_dir || runtime_dir[0] == '\0') {
        snprintf(runtime_fallback, sizeof(runtime_fallback), "/run/user/%u", (unsigned int)getuid());
        runtime_dir = runtime_fallback;
    }

    char sock_path[256];
    snprintf(sock_path, sizeof(sock_path), "%s/obsidian-ui.sock", runtime_dir);

    if (try_send(sock_path, cmd) == 0) {
        return 0;
    }

    pid_t pid = fork();
    if (pid == 0) {
        setsid();
        char daemon_path[512];
        snprintf(daemon_path, sizeof(daemon_path), "%s/.local/bin/obsidian-ui-daemon", home);
        if (!freopen("/dev/null", "r", stdin)) {
            _exit(127);
        }
        if (!freopen("/dev/null", "w", stdout)) {
            _exit(127);
        }
        if (!freopen("/dev/null", "w", stderr)) {
            _exit(127);
        }
        execl(daemon_path, daemon_path, (char *)NULL);
        _exit(127);
    }

    for (int i = 0; i < 40; i++) {
        usleep(50000);
        if (try_send(sock_path, cmd) == 0) {
            return 0;
        }
    }

    fprintf(stderr, "obsidian-ui-ctl: failed to connect to %s\n", sock_path);
    return 1;
}
