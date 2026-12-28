# `/etc/grub.d/10_linux` Quiet Boot Patch

To eliminate the `"Loading Linux ..."` and `"Loading initial ramdisk ..."` messages on boot, `install.sh` updates these three defaults in `/etc/grub.d/10_linux`:

```sh
quiet_boot="1"
quick_boot="0"
vt_handoff="0"
```

After updating, run:

```bash
sudo update-grub
```

Note: Debian package upgrades to `grub2-common` may replace `/etc/grub.d/10_linux`. You can safely reapply it anytime with:

```bash
./install.sh --skip-packages --skip-fonts --skip-hardware
```
