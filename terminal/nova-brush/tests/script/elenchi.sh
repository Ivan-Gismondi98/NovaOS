# Elenchi e dizionari.
elenco=(uno due "tre quattro"); elenco+=(cinque)
echo "${#elenco[@]} ${elenco[2]} ${elenco[-1]} ${!elenco[@]}"
for voce in "${elenco[@]}"; do echo "<$voce>"; done
unset 'elenco[1]'; echo "${elenco[*]} / ${!elenco[*]}"
echo "${elenco[@]:1:2} ${elenco[@]/u/U}"
declare -A eta=([Anna]=30 [Bruno]=41); eta[Carla]=25
echo "${eta[Bruno]} ${#eta[@]} ${eta[Carla]} ${eta[assente]-nessuna}"
[[ -v elenco && ! -v assente ]] && echo "elenco presente"
mapfile -t righe <<< $'prima\nseconda\nterza'; echo "${#righe[@]} ${righe[1]}"
IFS=, read -r a b resto <<< "x,y,z,w"; echo "$a $b $resto"
set -- "a b" c; for voce; do echo "[$voce]"; done; shift; echo "$1 $#"
