# Differenze note tra brush e bash. In `differenze.txt` ci sono i risultati di brush: se cambiano, aggiornare anche la
# documentazione.
declare -i calcolo=4+4; echo "calcolo in declare -i: $calcolo"
declare -A eta=([Anna]=30); [[ -v eta[Anna] ]]; echo "elemento di un dizionario con -v: $?"
elenco=(uno); [[ -v elenco[0] ]]; echo "elemento di un elenco con -v: $?"
f() { trap 'uscita=1' RETURN; }; f; trap - RETURN; echo "trap RETURN in una funzione: ${uscita:-0}"
{ exit 6; } & wait $!; echo "esito con wait \$!: $?"
printf 'anno con printf: %(%Y)T\n' 0 2> /dev/null || echo "anno con printf: assente"
shopt -s globstar; for file in **; do [ "$file" = script/dati.txt ] && trovato=1; done; echo "globstar: ${trovato:-0}"
[ -n "$(eval 'if then' 2> /dev/null; echo prosegue)" ]; echo "dopo un errore di sintassi in eval: $?"
(eval 'select voce in a b; do break; done') < /dev/null > /dev/null 2>&1; echo "select: $?"
