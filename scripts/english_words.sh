#!/bin/sh
# Writes the two English word lists of crates/hushpen-core/src/language.rs:
#   english_only.txt    words that no spelling dictionary of another language in Latin letters has
#   english_shared.txt  the other common English words
# The words come from SCOWL, up to size 35. The dictionaries only say which of them another language
# writes too. Do not edit the lists by hand. Run from the repository root:
#   docker run --rm -v "$PWD:/repo" ubuntu:24.04 sh /repo/scripts/english_words.sh
set -eu
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
out=/repo/crates/hushpen-core/src/language
work=$(mktemp -d)

apt-get update -qq
apt-get install -y -qq --no-install-recommends scowl hunspell >/dev/null
for p in de-de-frami de-ch-frami nl da no sv fr es it pt-pt pt-br ca pl cs sk sl hr ro hu tr id vi \
  sw af et lt lv is gl eu ga oc br; do
  apt-get install -y -qq --no-install-recommends "hunspell-$p" >/dev/null 2>&1 ||
    apt-get install -y -qq --no-install-recommends "myspell-$p" >/dev/null
done

# Lower case, without possessives: the check takes "'s" off a word itself.
for size in 10 20 35; do
  for kind in english-words american-words british-words english-contractions english-upper; do
    list="/usr/share/dict/scowl/$kind.$size"
    if [ -f "$list" ]; then cat "$list"; fi
  done
done | tr '[:upper:]' '[:lower:]' | grep -v "'s$" | sort -u >"$work/english"

for dic in /usr/share/hunspell/*.dic; do
  case $(basename "$dic") in en_*) continue ;; esac
  # -G prints the words of the input that the dictionary accepts.
  hunspell -i utf-8 -d "${dic%.dic}" -G <"$work/english" 2>/dev/null || true
done | sort -u >"$work/foreign"

# Words of apps and chat that many languages use now, and two accented spellings that SCOWL leaves
# out. All are listed, and none proves anything.
printf '%s\n' app apps email gonna gotta naïve ok okay online résumé wanna website wifi yeah |
  sort >"$work/loan"

mkdir -p "$out"
comm -23 "$work/english" "$work/foreign" | comm -23 - "$work/loan" | grep -E '^.{3,}$' >"$out/english_only.txt"
sort -u "$work/english" "$work/loan" | comm -23 - "$out/english_only.txt" >"$out/english_shared.txt"
chown --reference=/repo/scripts/english_words.sh "$out" "$out"/english_*.txt
wc -l "$out"/english_*.txt
