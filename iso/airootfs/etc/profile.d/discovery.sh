# shellcheck shell=sh
# DiscoveryOS: the terminal's colours and short names live in
# /usr/share/discovery/bashrc, which every interactive shell reads.

# Tools installed into your own account (Claude Code, dev boxes, the AUR) go
# in ~/.local/bin: on the command path for every login shell too, not only
# for terminals (5.60).
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) PATH="$HOME/.local/bin:$PATH" ;; esac
export PATH
