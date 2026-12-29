prova bash "5 due" bash -c 'a=(uno due); echo $((2 + 3)) ${a[1]}'
prova awk 6 awk '{ somma += $2 } END { print somma }' frutta.txt
prova sed "mela tre" sed -n 's/3/tre/p' frutta.txt
prova grep 2:pera\ 1 grep -nE '^p.*[0-9]$' frutta.txt
prova sort "$(printf 'pera 1\nuva 2\nmela 3')" sort -k2n frutta.txt
sequenza uniq "2 a" "printf 'a\na\nb\n' | uniq -c | head -n 1 | sed 's/^ *//'"
# Ogni programma usa un canale del disco per ogni cartella: qui sono in funzione dodici insieme.
sequenza "catena di programmi" insieme "echo insieme | cat | cat | cat | cat | cat | cat | cat | cat | cat | cat | cat"
sequenza "cut, tail, tr" UVA "tail -n 1 frutta.txt | cut -d' ' -f1 | tr a-z A-Z"
sequenza "wc, tee" 1000 'cat numeri.txt | tee copia.txt | wc -l && cmp numeri.txt copia.txt'
sequenza "head, yes" "$(printf 'si\nsi')" 'set +o pipefail; yes si | head -n 2'
prova sha256sum "67d4ff71d43921d5739f387da09746f405e425b07d727e4c69d029461d1f051f  numeri.txt" sha256sum numeri.txt
sequenza md5sum "numeri.txt: OK" 'md5sum numeri.txt > somma && md5sum -c somma'
sequenza base64 "ciao" 'echo ciao | base64 | base64 -d'
prova od " 6d 65 6c 61" od -An -tx1 -N4 frutta.txt
prova expr 42 expr 6 '*' 7
prova date 2026-12-26T00:00:00 date -u -d @1798243200 +%FT%T
prova uname "Linux x86_64" uname -sm
prova env X=1 env -i X=1
prova "basename, dirname" "b /a" bash -c 'echo $(basename /a/b) $(dirname /a/b)'
prova realpath /dati/lavoro realpath .
sequenza "cp, mv, rm" "altra.txt" \
    'mkdir d; cp numeri.txt d/una.txt; mv d/una.txt d/altra.txt; ls d; rm d/altra.txt; rmdir d'
sequenza "touch, chmod, stat" "0 regular empty file" 'touch vuoto; chmod 600 vuoto; stat -c "%s %F" vuoto; rm vuoto'
sequenza "mktemp, sleep" "/tmp" 'sleep 0.1; f=$(mktemp); dirname "$f"; rm "$f"'
sequenza split 3 'split -l 400 numeri.txt parte.; ls parte.* | wc -l; rm parte.*'
sequenza du "numeri.txt" 'du numeri.txt | cut -f2'
sequenza "find, xargs" 1003 'find . -name "*u*.txt" -print0 | xargs -0 cat | wc -l'
sequenza diff "2d1" 'set +o pipefail; sed 2d frutta.txt | diff frutta.txt - | head -n 1'
