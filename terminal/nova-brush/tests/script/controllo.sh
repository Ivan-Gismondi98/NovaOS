# Condizioni, cicli e funzioni.
somma=0; for i in 1 2 3 4 5; do ((i == 4)) && continue; somma=$((somma + i)); done; echo "$somma"
for ((i = 0; i < 3; i++)); do printf '%s ' "$i"; done; echo
n=0; while true; do ((++n >= 4)) && break; done; echo "$n"
until ((n == 0)); do ((n--)); done; echo "$n"
for parola in foto.jpg testo.txt altro; do
    case $parola in
        *.jpg | *.png) echo "$parola: immagine" ;;
        *.txt) echo "$parola: testo" ;;
        *) echo "$parola: ignoto" ;;
    esac
done
if [[ nova-os =~ ^([a-z]+)-(.*)$ && 3 -gt 2 ]]; then echo "${BASH_REMATCH[1]} ${BASH_REMATCH[2]}"; fi
[[ abc == a* ]] && echo "modello"; [[ abc == "a*" ]] || echo "testo"
[ -z "" ] && [ "a" != "b" ] && echo "test"
fattoriale() { local n=$1; if ((n <= 1)); then echo 1; else echo $((n * $(fattoriale $((n - 1))))); fi; }
fattoriale 10
esterna=fuori; cambia() { local esterna=dentro; echo "$esterna $#: $*"; return 7; }
cambia uno "due tre"; echo "$? $esterna"
opzioni() { local OPTIND=1 o; while getopts "ab:" o; do echo "$o ${OPTARG:-}"; done; shift $((OPTIND - 1)); echo "resto $*"; }
opzioni -a -b valore altro
false || echo "oppure"; true && ! false && echo "negato"
{ echo gruppo; false; }; echo "$?"
