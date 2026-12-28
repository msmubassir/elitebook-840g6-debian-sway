CC      ?= cc
CFLAGS  ?= -O2 -Wall -Wextra -Werror
TARGET  := obsidian-ui-ctl
PREFIX  ?= $(HOME)/.local

all: $(TARGET)

$(TARGET): obsidian-ui-ctl.c
	$(CC) $(CFLAGS) -o $@ $<

install: $(TARGET)
	install -Dm755 $(TARGET) "$(PREFIX)/bin/$(TARGET)"

clean:
	rm -f $(TARGET)

.PHONY: all install clean
