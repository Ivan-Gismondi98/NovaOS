# prova.sh nome porta pagina aperture [online]
cd ~/browser-prova-tmp/prova9/loc; unset DISPLAY WAYLAND_DISPLAY; export PULSE_SERVER=unix:/nessun-audio
rm -rf ./o/$1; mkdir -p o/$1; python3 -I loc2.py $2 $3 $5 > o/$1/r 2>o/$1/e & P=$!; sleep .5
u=(); for i in $(seq $4); do u+=(https://www.ansa.it/); done
NOVA_AUTORITA=$PWD/ca.der HTTPS_PROXY=http://127.0.0.1:$2 timeout -k 3 100 ../prog/siti2 ../prog/nova-engine o/$1 "${u[@]}" > o/$1/log 2>&1 </dev/null; echo "$1 esito $? $(wc -l < o/$1/r) richieste"; kill $P; wait $P 2>/dev/null
