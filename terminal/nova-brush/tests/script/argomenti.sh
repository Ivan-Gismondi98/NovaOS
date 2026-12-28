# Usato da comandi.sh, ma si esegue anche da solo.
echo "$#"; for a in "$@"; do echo "<$a>"; done
echo "${BASH_SOURCE[0]##*/}"
return 3 2> /dev/null || exit 3
