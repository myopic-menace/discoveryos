#!/usr/bin/env bash
# DiscoveryOS: moves Local AI's and Handy's models to a folder on another
# drive and leaves everything working: Ollama is told the new folder, and
# the other folders are linked back from where the apps look for them.
# Safe to run again; nothing is deleted until its copy is checked.
#
#   bash move-ai-models.sh "/mnt/Big drive/AI Models"          move them
#   bash move-ai-models.sh "/mnt/Big drive/AI Models" --undo   put them back
set -euo pipefail

DEST="${1:-}"; DEST="${DEST%/}"
OLLAMA_CONF=/etc/systemd/system/ollama.service.d/discovery-models.conf
UNDO=0; [ "${2:-}" = "--undo" ] && UNDO=1

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
die()  { printf '\n\033[1;31m%s\033[0m\n' "$*" >&2; exit 1; }

[ "$(id -u)" -ne 0 ] || die "Run this as yourself, without sudo. It asks for your password when it needs it."
[ -n "$DEST" ] || die "Say which folder: bash move-ai-models.sh \"/mnt/Big drive/AI Models\""
command -v rsync >/dev/null || die "rsync is missing. Install it with: sudo pacman -S rsync"
[ -d "$DEST" ] || die "The folder $DEST isn't there. Is that drive plugged in and opened?"

# The drive must really be there, or the models would land on the system drive.
MNT=$(findmnt -n -o TARGET -T "$DEST")
FS=$(findmnt -n -o FSTYPE -T "$DEST")
case "$MNT" in /|/home|/var) die "$DEST is on the system drive ($MNT). Open the other drive first." ;; esac
case "$FS" in
  ext4|btrfs|xfs|f2fs) LINUXFS=1; RS=(-aH --inplace) ;;   # in place: stopped half way, no half model is left under an odd name
  ntfs3|ntfs|fuseblk)  LINUXFS=0; RS=(-rlt --inplace) ;;
  *) die "That drive is $FS, which can't hold links or program files that the voice and picture add-ons need. Use a drive formatted for Linux (ext4 or btrfs)." ;;
esac

# Where each app keeps its models, and the folder each gets on the drive.
ITEMS=(
  "$HOME/.local/share/discovery/local-ai-addons|$DEST/Local AI voice and pictures"
  "$HOME/.local/share/com.pais.handy/models|$DEST/Handy"
  "$HOME/.cache/huggingface|$DEST/Hugging Face"
)

# Same file contents on both sides, and really on the drive?
# What was there first is deleted after this. "same [sudo] FROM TO"
same() {
  local pre=() changes line
  say "Checking the copy, which takes about as long as making it..."
  [ "$1" = sudo ] && { pre=(sudo); shift; }
  "${pre[@]}" sync -f "$2" || return 1
  # A read failure with no stdout is not proof of a match. Check rsync's
  # status before interpreting its output, and compare contents before deletion.
  changes=$("${pre[@]}" rsync -n -i --checksum "${RS[@]}" "$1/" "$2/") || return 1
  [ -z "$changes" ] && return 0
  while IFS= read -r line; do
    [[ "$line" == .d* ]] || return 1  # ignore directory metadata only
  done <<< "$changes"
}

# A file that came over wrong at the right size and time is passed over by a
# plain copy, however often this is run: what differs is copied once more.
again() {
  local pre=(); [ "$1" = sudo ] && { pre=(sudo); shift; }
  say "Something didn't come over right. Copying that again..."
  "${pre[@]}" rsync "${RS[@]}" --checksum "$1/" "$2/" || return 1
  same "${pre[@]}" "$1" "$2"
}

# ---- Stop what uses the models --------------------------------------------
pgrep -x local-ai >/dev/null && die "Close Local AI first (and wait for any download in it to finish), then run this again."
HANDY_WAS_ON=0
if pgrep -f '/var/lib/discovery-handy/app' >/dev/null; then
  HANDY_WAS_ON=1; say "Stopping Handy for a moment..."
  pkill -f '/var/lib/discovery-handy/app' || true; sleep 2
fi
start_handy() { [ "$HANDY_WAS_ON" = 1 ] && command -v handy >/dev/null && setsid -f handy --start-hidden --no-tray >/dev/null 2>&1 || true; }
trap start_handy EXIT

# ---- Ollama (Local AI's text models) --------------------------------------
# Ollama 0.40 and later keep the names of the models they put together
# themselves (the ones from Hugging Face) in manifests-v2 only.
ollama_parts() {  # the folders of models inside $1
  local p
  for p in blobs manifests manifests-v2; do if sudo test -d "$1/$p"; then echo "$p"; fi; done
}
ollama_size() {  # bytes
  local d="$1" p parts=()
  for p in $(ollama_parts "$d"); do parts+=("$d/$p"); done
  if [ "${#parts[@]}" = 0 ]; then echo 0; else sudo du -sbc "${parts[@]}" | tail -1 | cut -f1; fi
}
ollama_dir() {  # the folder holding them now
  local c conf=""
  [ -f "$OLLAMA_CONF" ] && conf=$(sed -n 's/^Environment="\{0,1\}OLLAMA_MODELS=\(.*\)$/\1/p' "$OLLAMA_CONF" | sed 's/"$//')
  for c in "$conf" /var/lib/ollama /var/lib/ollama/models /var/lib/ollama/.ollama/models; do
    [ -n "$c" ] && sudo test -d "$c/blobs" && { sudo test -d "$c/manifests" || sudo test -d "$c/manifests-v2"; } && { echo "$c"; return; }
  done
}
ollama_names() { ollama list 2>/dev/null | awk 'NR>1{print $1}' | sort; }
wait_ollama() { for _ in $(seq 30); do ollama list >/dev/null 2>&1 && return 0; sleep 1; done; return 1; }

move_ollama() {  # from to
  local from="$1" to="$2" before after d parts
  say "Ollama: moving text models from $from to $to"
  before=$(wait_ollama && ollama_names || true)
  sudo systemctl stop ollama.service
  sudo mkdir -p "$to"
  parts=$(ollama_parts "$from")
  for d in $parts; do sudo rsync "${RS[@]}" --info=progress2 "$from/$d" "$to/"; done
  for d in $parts; do same sudo "$from/$d" "$to/$d" || again sudo "$from/$d" "$to/$d" || die "The copy of $d doesn't match. Nothing was deleted; Ollama still uses $from. Start it again with: sudo systemctl start ollama"; done
  sudo chown -R ollama:ollama "$to"
  sudo discovery ai models "$to"
  wait_ollama || die "Ollama didn't start from the new folder. The old copy is still in $from. Undo with: sudo discovery ai models '$from'"
  after=$(ollama_names)
  if [ -n "$before" ] && [ "$before" != "$after" ]; then
    sudo discovery ai models "$from"
    die "Ollama didn't see the same models in the new folder, so it was pointed back to $from. Nothing was deleted."
  fi
  for d in $parts; do sudo rm -rf "${from:?}/$d"; done
  echo "Ollama now keeps models in $to ($(echo "$after" | grep -c . || true) models)."
}

# ---- Folders linked back from where the apps look ------------------------
drop_old() {  # src dst: the folder that was there first, once the link is in its place
  local old="$1.old-before-move"
  if [ -d "$old" ] && [ ! -L "$old" ] && same "$old" "$2"; then rm -rf "$old"; fi
}

move_link() {  # src dst
  local src="$1" dst="$2"
  if [ -L "$src" ]; then
    [ "$(readlink -f "$src")" = "$(readlink -f "$dst")" ] && { drop_old "$src" "$dst"; echo "Already moved: $src"; return; }
    echo "Skipped $src: it's already a link to somewhere else ($(readlink "$src"))."; return
  fi
  [ -d "$(dirname "$src")" ] || { echo "Skipped $src: that app isn't set up here."; return; }
  say "Moving $src"
  mkdir -p "$dst"
  if [ -d "$src" ]; then
    rsync "${RS[@]}" --info=progress2 "$src/" "$dst/"
    same "$src" "$dst" || again "$src" "$dst" || die "The copy of $src doesn't match, so nothing was changed there."
    mv "$src" "$src.old-before-move"
    ln -s "$dst" "$src"
  elif [ ! -e "$src" ] && [ -d "$src.old-before-move" ] && [ ! -L "$src.old-before-move" ]; then
    # A previous run stopped after renaming the source but before linking it.
    # Do not point the app at an unchecked or newly empty destination.
    if ! same "$src.old-before-move" "$dst"; then
      # Restore the original name without overwriting anything that appeared.
      mv -nT -- "$src.old-before-move" "$src" || die "The original models are still in $src.old-before-move. The move could not be finished."
      [ ! -e "$src.old-before-move" ] || die "The original models are still in $src.old-before-move. The app's folder appeared again; no files were replaced."
      die "The interrupted copy did not match. The original models are back in $src; the destination was left alone."
    fi
    ln -s "$dst" "$src"
  else
    ln -s "$dst" "$src"   # nothing there yet: new downloads go to the other drive
  fi
  drop_old "$src" "$dst"
  echo "Done: $src -> $dst"
}

unlink_back() {  # src dst
  local src="$1" dst="$2"
  # Stopped after the link was taken away: the whole copy only needs its name.
  if [ ! -e "$src" ] && [ ! -L "$src" ] && [ -d "$src.coming-back" ] && [ -d "$dst" ] && same "$dst" "$src.coming-back"; then ln -s "$dst" "$src"; fi
  [ -L "$src" ] && [ "$(readlink -f "$src")" = "$(readlink -f "$dst")" ] || { echo "Not moved, left alone: $src"; return; }
  # Room first: a copy that ran out half way would leave the app with part of its models.
  local need free
  need=$(du -sb "$dst" | cut -f1); free=$(df --output=avail -B1 "$(dirname "$src")" | tail -1)
  [ "$need" -lt $((free - 2000000000)) ] || die "There isn't room to put $src back ($((need / 1000000000)) GB, $((free / 1000000000)) GB free). It was left on $DEST and still works from there."
  say "Putting back $src"
  # Beside the link first: stopped half way, the app still opens the other
  # copy, and running this again carries on.
  rsync -aH --inplace --info=progress2 "$dst/" "$src.coming-back/"
  same "$dst" "$src.coming-back" || die "The copy back of $src doesn't match. The other copy is kept in $dst."
  rm "$src"; mv "$src.coming-back" "$src"
  rm -rf "$dst"
}

# ---- Room on the drive ----------------------------------------------------
if [ "$UNDO" = 0 ]; then
  need=0
  for it in "${ITEMS[@]}"; do s="${it%%|*}"; [ -d "$s" ] && [ ! -L "$s" ] && need=$((need + $(du -sb "$s" | cut -f1))); done
  OLD_OLLAMA=$(command -v ollama >/dev/null && ollama_dir || true)
  [ -n "$OLD_OLLAMA" ] && [ "$OLD_OLLAMA" != "$DEST/Ollama" ] && need=$((need + $(ollama_size "$OLD_OLLAMA")))
  free=$(df --output=avail -B1 "$DEST" | tail -1)
  printf 'Models to move: %s GB. Free there: %s GB.\n' $((need / 1000000000)) $((free / 1000000000))
  [ "$need" -lt $((free - 2000000000)) ] || die "There isn't room on that drive. Nothing was moved."

  for it in "${ITEMS[@]}"; do move_link "${it%%|*}" "${it#*|}"; done

  if [ -n "$OLD_OLLAMA" ]; then
    if [ "$LINUXFS" = 0 ]; then
      say "Ollama's text models stay in $OLD_OLLAMA: that drive is $FS, and Ollama's own account can't save to that kind of drive."
    elif [ "$OLD_OLLAMA" = "$DEST/Ollama" ]; then
      echo "Already moved: Ollama's text models"
    else
      # Ollama runs as its own account: it needs to get through the folders above.
      p="$DEST"; while [ "$p" != "/" ]; do sudo -u ollama test -x "$p" || sudo chmod o+x "$p"; [ "$p" = "$MNT" ] && break; p=$(dirname "$p"); done
      move_ollama "$OLD_OLLAMA" "$DEST/Ollama"
      echo "$OLD_OLLAMA" > "$DEST/Ollama.moved-from"
    fi
  fi

  # Anything else that looks like models, for you to decide on.
  for o in "$HOME/.ollama/models" "$HOME/.lmstudio/models" "$HOME/.cache/lm-studio" "$HOME/.local/share/nomic.ai" "$HOME/ComfyUI/models" "$HOME/.cache/whisper" "$HOME/.local/share/jan" "$HOME/.cache/torch"; do
    [ -d "$o" ] && [ ! -L "$o" ] && echo "Also found (not moved): $o ($(du -sh "$o" | cut -f1))"
  done
  say "All done. Everything in $DEST:"
else
  for it in "${ITEMS[@]}"; do unlink_back "${it%%|*}" "${it#*|}"; done
  if [ -f "$DEST/Ollama.moved-from" ]; then
    back=$(cat "$DEST/Ollama.moved-from")
    need=$(ollama_size "$DEST/Ollama"); free=$(df --output=avail -B1 "$(dirname "$back")" | tail -1)
    [ "$need" -lt $((free - 2000000000)) ] || die "There isn't room to put Ollama's text models back in $back ($((need / 1000000000)) GB, $((free / 1000000000)) GB free). They were left in $DEST/Ollama and still work from there."
    move_ollama "$DEST/Ollama" "$back"
    sudo rm -rf "$DEST/Ollama" "$DEST/Ollama.moved-from"
  fi
  say "Put back. What's left in $DEST:"
fi
du -sh "$DEST"/* 2>/dev/null || true
