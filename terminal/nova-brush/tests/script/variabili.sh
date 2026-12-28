# Valori, espansioni e calcoli.
nome="NOVA OS"; vuota=
echo "$nome ${#nome} ${nome,,} ${nome/OS/sistema} ${nome:0:4} ${nome%% *} ${nome#* }"
echo "${vuota:-predefinita} ${assente-manca} ${vuota:+mai}|${nome:+presente}"
: "${assente:=assegnata}"; echo "$assente"
percorso=/dati/archivi/foto.tar.gz
echo "${percorso##*/} ${percorso%/*} ${percorso%%.*} ${percorso##*.}"
echo $((7 * 6)) $((17 % 5)) $((2 ** 10)) $((0xff)) $((5 > 3 ? 1 : 0)) $((1 << 4 | 1))
n=5; ((n += 3)); echo "$n $((n++)) $n $((--n))"
parole="uno   due  tre"; echo $parole; echo "$parole"
IFS=:; set -- $(echo "a:b:c"); unset IFS; echo "$# $2 $*"
printf '%05d|%-6s|%x|%.2f|%q\n' 42 ab 255 3.14159 "due parole"
printf -v testo '%s-' 1 2 3; echo "$testo"
echo $'riga\tcon\ttabulazioni' "\$nome" '$nome'
declare -i intero=8; echo "$intero"
readonly fissa=1; (fissa=2) 2>/dev/null; echo "stato $?"
riferimento=nome; echo "${!riferimento}"
echo {1..5} {a,b}{1,2} {10..0..5}
