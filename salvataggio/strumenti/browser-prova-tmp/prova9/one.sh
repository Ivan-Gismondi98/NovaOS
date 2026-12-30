q=$1; n=$2; shift 2; mkdir -p out/$n; python3 -I ponte3.py $q > out/$n/p 2>/dev/null & P=$!; sleep .6
HTTPS_PROXY=http://127.0.0.1:$q timeout -k 3 120 prog/siti2 prog/nova-engine out/$n "$@" 2>&1 </dev/null | python3 -u -I ../ts.py > out/$n/log; e=${PIPESTATUS[0]}; sleep .4; kill $P; wait $P 2>/dev/null
echo "$n esito $e panicked $(grep -ac panicked out/$n/log) $(grep -aoE ' in [0-9.]+s$' out/$n/log | paste -sd' ')"
