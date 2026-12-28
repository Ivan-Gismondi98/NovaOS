# `/dev/null`: ciò che si scrive scompare, e a leggerlo è vuoto.
echo mai visto > /dev/null; echo "stato $?"
echo neppure questo >> /dev/null; echo "stato $?"
comando-assente 2> /dev/null; echo "stato $?"
{ echo uno; echo due >&2; } > /dev/null 2>&1; echo "stato $?"
{ echo visibile; echo nascosto >&2; } 2> /dev/null
echo anche questo &> /dev/null; echo "stato $?"
read -r riga < /dev/null; echo "stato $? <$riga>"
while read -r riga; do echo mai; done < /dev/null
echo "<$(< /dev/null)>"
exec 5> /dev/null; echo nulla >&5; exec 5>&-; echo fine
"$SHELL_DI_PROVA" -c 'echo nascosto; echo nascosto >&2; exit 4' > /dev/null 2>&1; echo "stato $?"
"$SHELL_DI_PROVA" -c 'read -r riga; echo "stato $? <$riga>"' < /dev/null
