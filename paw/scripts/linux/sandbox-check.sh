#!/bin/sh
# Checks Paw's Linux sandbox for real: runs commands through `paw --paw-sandbox`
# (bubblewrap, and Landlock for "only these programs") and expects writes
# outside the allowed folders, the network when off, and unlisted programs
# to fail. Run as a normal user: paw/scripts/linux/build.sh test does.
#   sandbox-check.sh /path/to/paw
set -u
PAW=${1:?the paw binary}
# Outside temp, which the sandbox always lets commands write (as Paw does).
T=$(mktemp -d "$HOME/paw-sandbox-check.XXXXXX")
mkdir -p "$T/proj"
cd "$T/proj" || exit 1
fails=0
rules() { printf '{"write":["%s","/tmp"],"network":%s,"programs":%s}' "$T/proj" "$1" "$2" > "$T/rules.json"; }
ok()   { if "$PAW" --paw-sandbox "$T/rules.json" sh -c "$2" >"$T/out" 2>&1; then echo "ok    $1"; else echo "FAIL  $1 (should work): $(cat "$T/out")"; fails=$((fails+1)); fi; }
no()   { if "$PAW" --paw-sandbox "$T/rules.json" sh -c "$2" >"$T/out" 2>&1; then echo "FAIL  $1 (should be refused): $(cat "$T/out")"; fails=$((fails+1)); else echo "ok    $1 — refused: $(head -c 160 "$T/out" | tr '\n' ' ')"; fi; }

rules false null
ok "write inside the project"            "echo hi > inside.txt && cat inside.txt"
no "write in the home folder"             "echo hi > \$HOME/paw-sandbox-escape.txt"
no "write in /etc"                        "echo hi > /etc/paw-sandbox-escape"
no "network when it's off"                "curl -sS -m 5 -o /dev/null https://example.com"
ok "/dev/null stays writable"             "echo hi > /dev/null"
ok "temp stays writable"                  "echo hi > /tmp/paw-sandbox-tmp-\$\$ && rm /tmp/paw-sandbox-tmp-\$\$"
[ ! -e "$HOME/paw-sandbox-escape.txt" ] || { echo "FAIL  the home folder was written"; fails=$((fails+1)); }

rules true null
ok "network when it's on"                 "curl -sS -m 10 -o /dev/null https://example.com"

rules true '["git","ls","cat"]'
ok "a listed program (ls)"                "ls / >/dev/null"
ok "a listed program with a pipe"         "ls / | cat >/dev/null"
ok "git and its helpers (git-remote-https)" "git ls-remote https://github.com/git/git HEAD"
no "an unlisted program (curl)"           "curl -sS -m 5 -o /dev/null https://example.com"
no "an unlisted program by its path"      "/usr/bin/id"
cp /usr/bin/id "$T/proj/myid"
no "an unlisted program copied into the project" "./myid"

rm -rf "$T"
echo
if [ "$fails" -eq 0 ]; then echo "sandbox: all checks passed"; else echo "sandbox: $fails check(s) failed"; exit 1; fi
