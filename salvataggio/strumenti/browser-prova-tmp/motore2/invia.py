#!/usr/bin/env python3
"""invia.py <fifo> comando... : clic X Y | testo TESTO | segreto (dalla riga successiva dello standard input) |
tasto NOME... (tab, ret, esc, pgdn, pgup, ctrl+l) | riposa N | foto NOME | fine. Un comando per argomento."""
import sys
S={' ':'spc','.':'dot',':':'shift dot','-':'slash','_':'shift slash','/':'shift 7',',':'comma',';':'shift comma','!':'shift 1','"':'shift 2','$':'shift 4','%':'shift 5','&':'shift 6','(':'shift 8',')':'shift 9','=':'shift 0','?':'shift minus',"'":'minus','@':'alt_r semicolon','#':'alt_r apostrophe','[':'alt_r bracket_left',']':'alt_r bracket_right','+':'bracket_right','*':'shift bracket_right','<':'less','>':'shift less','\\':'grave_accent','|':'shift grave_accent','^':'shift equal'}
def text(t):
    o=[]
    for c in t:
        if c in S:k=S[c]
        elif c.isascii() and c.isalnum():k=c if not c.isupper() else 'shift '+c.lower()
        else: sys.exit('lettera non prevista')
        o.append('tasti '+k)
    return o
out=[]
for a in sys.argv[2:]:
    w=a.split()
    if w[0]=='clic': out+=[f'punta {w[1]} {w[2]}','premi','rilascia']
    elif w[0]=='testo': out+=text(a[6:])
    elif w[0]=='segreto': out+=text(sys.stdin.readline().rstrip('\n'))
    elif w[0]=='tasto': out+=['tasti '+k.replace('+',' ') for k in w[1:]]
    elif w[0]=='riposa': out.append(a)
    elif w[0]=='foto': out.append('fotografa '+w[1])
    elif w[0]=='fine': out.append('fine')
    else: sys.exit('comando sconosciuto: '+w[0])
open(sys.argv[1],'w').write('\n'.join(out)+'\n')
