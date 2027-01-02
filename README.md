# Arch package lists for DiscoveryOS

Copies of Arch Linux's package lists (`core.db`, `extra.db`, `multilib.db`)
from https://archive.archlinux.org/repos/, one folder per day, unchanged.
DiscoveryOS computers fetch them from here because it is quick everywhere,
and from the archive when a day is not here. A daily job fills this branch
(`tools/package-lists.sh` on `main`) and removes days older than twelve days.
The branch is rewritten each time, so it has no history worth keeping.
