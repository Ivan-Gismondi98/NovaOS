# Comandi collegati, sottoshell e programmi. Il programma avviato è la shell stessa.
sh=$SHELL_DI_PROVA
echo "a b c" | { read -r x y; echo "$y|$x"; }
printf '%s\n' uno due tre | while read -r riga; do echo "[$riga]"; done
echo "$(echo interno $(echo profondo))"
x=1; (x=2; echo "$x"); echo "$x"
false | true; echo "$? ${PIPESTATUS[*]}"; set -o pipefail; false | true; echo "$?"; set +o pipefail
"$sh" -c 'echo "$0 $# $1"' nome "due parole" tre
"$sh" -c 'exit 9'; echo "stato $?"
"$sh" -c 'while read -r r; do echo "<$r>"; done' < script/dati.txt
"$sh" -c 'echo su file; echo errore >&2' > uscita.txt 2> errore.txt
read -r a < uscita.txt; read -r b < errore.txt; echo "$a, $b"
"$sh" -c 'echo aggiunto' >> uscita.txt; echo "$(< uscita.txt)"
echo flusso | "$sh" -c 'read -r r; echo "$r passato"' | { read -r r; echo "$r due volte"; }
"$sh" -c 'echo tutti e due; echo insieme >&2' 2>&1 | { read -r a; read -r b; echo "$a, $b"; }
v=nascosta; export esportata=visibile; "$sh" -c 'echo "${v-assente} $esportata $solo"' ; solo=una "$sh" -c 'echo "$solo"'
"$sh" -c 'for ((i = 0; i < 20000; i++)); do echo "riga $i"; done' | { n=0; while read -r r; do ((n++)); done; echo "$n $r"; }
"$sh" script/argomenti.sh "a b" '' c; echo "stato $?"
"$sh" script/assente.sh 2> /dev/null; echo "stato $?"
comando-assente 2> /dev/null; echo "stato $?"
script/argomenti.sh 2> /dev/null; echo "stato $?"
(exec "$sh" -c 'exit 5'); echo "stato $?"
. script/argomenti.sh incluso; echo "stato $?"
{ echo dopo; } & wait; echo "stato $?"
