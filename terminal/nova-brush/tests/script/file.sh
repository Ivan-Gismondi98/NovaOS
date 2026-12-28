# Lettura e scrittura di file.
echo prima > file.txt; echo seconda >> file.txt
while IFS= read -r riga; do echo "letto: $riga"; done < file.txt
echo "$(< file.txt)"
[ -f file.txt ] && [ -s file.txt ] && [ ! -d file.txt ] && [ ! -e assente.txt ] && echo "file riconosciuto"
{ echo uno; echo due; } > gruppo.txt; exec 3< gruppo.txt; read -r a <&3; read -r b <&3; exec 3<&-; echo "$a $b"
exec 4> quattro.txt; echo "sul quattro" >&4; exec 4>&-; read -r a < quattro.txt; echo "$a"
echo sostituito > file.txt; read -r a < file.txt; echo "$a"
set -C; echo rifiutato 2>/dev/null > file.txt; echo "stato $?"; set +C
read -r a < assente.txt; echo "stato $?"
echo prova1 > modello1.dat; echo prova2 > modello2.dat
echo modello*.dat; echo nessuno*.dat; shopt -s nullglob; echo nessuno*.dat; shopt -u nullglob
cat() { local riga; while IFS= read -r riga; do echo "$riga"; done; }
cat << FINE
con ${a} e $((1 + 1))
FINE
cat << 'FINE'
senza ${a}
FINE
cat <<- FINE
	rientro tolto
	FINE
