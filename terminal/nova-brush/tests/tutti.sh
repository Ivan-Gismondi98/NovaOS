# Esegue ogni script in NOVA OS e ne conserva i risultati: `tools/nova-dev` li confronta con quelli di bash.
PATH=/programmi
export SHELL_DI_PROVA=/programmi/brush
numero=0
for script in script/*.sh; do
    nome=${script##*/}
    nome=${nome%.sh}
    brush "$script" > "esiti-$nome.txt" 2> "errori-$nome.txt"
    echo "stato $?" >> "esiti-$nome.txt"
    ((++numero))
done
echo "Script eseguiti: $numero"
brush differenze.sh > esiti-differenze.txt 2> /dev/null
/dati/hexyl --version 2> /dev/null
[ $? = 126 ] && echo "Programma tra i documenti rifiutato"
brush -c 'echo "$$"' 2> /dev/null || echo "Numero del processo rifiutato"
hexyl --color=never --border=ascii --no-position < script/dati.txt | { read -r riga; read -r riga; echo "$riga"; }
