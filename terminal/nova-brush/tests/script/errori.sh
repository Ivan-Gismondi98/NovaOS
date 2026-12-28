# Uscite ed errori.
trap 'echo "uscita $?"' EXIT
trap 'echo "errore $?"' ERR
false
(set -e; false; echo mai); echo "stato $?"
(set -u; echo "$assente"; echo mai) 2> /dev/null; echo "diverso da zero: $(($? != 0))"
eval 'echo valutato; (exit 3)'; echo "stato $?"
(eval 'if then') 2> /dev/null; echo "stato $?"
trap - ERR
set -e
if false; then :; fi
echo "ancora qui"
false
echo mai
