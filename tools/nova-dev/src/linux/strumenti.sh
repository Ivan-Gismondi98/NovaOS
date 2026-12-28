for formato in gzip bzip2 xz; do
    sequenza $formato 1000 "$formato -c numeri.txt | $formato -dc | wc -l"
done
sequenza tar "frutta.txt" 'tar -czf a.tar.gz frutta.txt; mkdir t; tar -xzf a.tar.gz -C t; ls t; cmp t/frutta.txt frutta.txt; rm -r t'
prova perl "3-2-1" perl -e 'print join "-", reverse 1..3'
sequenza git "prima" '
    export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@b GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@b
    git init -q --template= r; cd r; cp ../frutta.txt .; git add .; git commit -qm prima; git log --format=%s; git status --short'
prova python "3.12 [1, 4, 9]" python3.12 -c '
import json, sys
print(f"{sys.version_info[0]}.{sys.version_info[1]}", json.dumps([n * n for n in range(1, 4)]))'

# Blocchi: il secondo programma attende il primo, e tre modificano insieme lo stesso archivio.
sequenza flock $'occupato\nlibero' '
    echo libero > esito
    flock blocco sleep 2 &
    sleep 1
    flock --nonblock blocco true || echo occupato
    flock blocco cat esito'
sequenza sqlite "60 ok" '
    cat > conto.py <<FINE
import sqlite3, sys
archivio = sqlite3.connect("conto.db", timeout=60)
if sys.argv[1] == "crea":
    archivio.executescript("create table conto (valore integer); insert into conto values (0);")
elif sys.argv[1] == "aggiunge":
    for _ in range(20):
        with archivio:
            archivio.execute("update conto set valore = valore + 1")
else:
    print(*archivio.execute("select valore from conto").fetchone(), *archivio.execute("pragma integrity_check").fetchone())
FINE
    python3.12 conto.py crea
    for _ in 1 2 3; do python3.12 conto.py aggiunge & done; wait
    python3.12 conto.py legge'

# Due programmi che comunicano con la rete di questo computer.
python3.12 -u -m http.server 8080 --bind 127.0.0.1 > server.txt 2>&1 &
server=$!
prova "curl, python http.server" "$(cat frutta.txt)" \
    curl --silent --retry 20 --retry-connrefused --retry-delay 1 http://127.0.0.1:8080/frutta.txt
kill $server || true
wait $server || true
[[ $errati == 0 ]] || cat server.txt
