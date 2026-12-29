CC      ?= cc
CFLAGS  ?= -O2 -Wall -Wextra -Werror
TARGET  := sway-sync
PREFIX  ?= $(HOME)/.local

all: $(TARGET)

$(TARGET): sway-sync.c
	$(CC) $(CFLAGS) -o $@ $<

install: $(TARGET)
	install -Dm755 $(TARGET) "$(PREFIX)/bin/$(TARGET)"

clean:
	rm -f $(TARGET)

.PHONY: all install clean
