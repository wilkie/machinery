# media

What the machines' tests, benchmarks and conformance corpus run: scripts
that fetch free software from its archives and build disks and ROMs from
it. Nothing fetched or built is in the repository; any clone makes the
same bytes.

    sh media/fetch.sh     # into media/cache; each file's SHA-256 checked
    sh media/build.sh     # into media/built; --check compares SHA256SUMS

Needs curl, unzip, mtools, python3, and for the BIOS bcc, as86 (Ubuntu:
`bcc`, `bin86`), gcc and perl.

| built | what | from |
|-|-|-|
| `BIOS-bochs-legacy-at` | the Bochs project's legacy BIOS (LGPL), patched for a real AT (`patches/rombios-2.7-at.patch`) | Bochs 2.7, SourceForge |
| `VGABIOS-lgpl-latest` | the LGPL VGABIOS 0.8a | Bochs 2.7 |
| `lemm.img` | a FreeDOS boot floppy running Psygnosis' Xmas Lemmings 1992 demo (a free promotional release) | archive.org `msdos_xmaslm92` |
| `jetpack.img` | the same, Adept Software's Jetpack 1.5 (freeware since 1998) | archive.org `Jetpack` |
| `omf.img`, `omf_hd.img` | a boot floppy and a 20 MB fixed disk holding One Must Fall: 2097 (freeware since 1999) | archive.org `OneMustFall2097` |

The disks boot FreeDOS 1.4 (GPL; ibiblio) with HimemX 3.39 (its release
on GitHub); `freedos.sh` makes the floppy, the same on every build (fixed
dates, serial and file order).

`MEDIA_CACHE` and `MEDIA_OUT` move the two directories.

Not here, and not fetched: AMI's AT BIOS, IBM's VGA and EGA BIOSes, the
character ROMs and MS-DOS are not free. The tests that want them read
them from `~/roms` (or `PC_ROMS`) and skip without them.
