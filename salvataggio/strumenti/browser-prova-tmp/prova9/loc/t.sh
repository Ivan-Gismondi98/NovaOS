# t.sh nome porta pagina aperture terzi -> una riga
cd ~/browser-prova-tmp/prova9/loc; TERZI=$5 bash prova.sh $1 $2 $3 $4 online >/dev/null
python3 -I segni.py o/$1/sito-*.ppm | awk -v n="$1 [$5]" '{split($3,a,"=");split($4,b,"=");split($5,c,"="); s=s ($2=="verde"?"V":"-") (a[2]>500?"C":"-") (b[2]>100?"M":"-") (c[2]>100?"U":"-") " "} END{print n": "s}'
