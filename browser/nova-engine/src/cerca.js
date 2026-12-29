// Cerca un testo nella pagina e seleziona un risultato. La pagina può cambiare ciò che questo programma usa: ciò che
// restituisce vale quanto un suo testo.
(function (wanted, step) {
    const selection = getSelection();
    if (!wanted || !document.body) {
        if (selection) selection.removeAllRanges();
        return "0/0";
    }
    // Un risultato può stare in più elementi della stessa riga, non in due paragrafi.
    const INLINE = /^(A|ABBR|B|BDI|BDO|CITE|CODE|DATA|DEL|DFN|EM|FONT|I|INS|KBD|LABEL|MARK|Q|S|SAMP|SMALL|SPAN|STRONG|SUB|SUP|TIME|U|VAR|WBR)$/i;
    const HIDDEN = /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA|SELECT|TITLE|IFRAME|OBJECT)$/i;
    const MOST_TEXT = 2000000, MOST_FOUND = 1000;
    const walker = document.createTreeWalker(document.body, 5, (node) =>
        node.nodeType === 1 && HIDDEN.test(node.localName) ? 2 : 1);
    const nodes = [], starts = [], parts = [];
    let length = 0;
    while (length < MOST_TEXT && walker.nextNode()) {
        const node = walker.currentNode;
        if (node.nodeType === 3) {
            nodes.push(node);
            starts.push(length);
            parts.push(node.data);
            length += node.data.length;
        } else if (!INLINE.test(node.localName)) {
            parts.push("\uffff");
            length += 1;
        }
    }
    const pattern = wanted.trim().replace(/[\\^$.*+?()[\]{}|\/]/g, "\\$&").replace(/\s+/g, "\\s+");
    if (!pattern) return "0/0";
    // Il nodo che contiene una posizione.
    const holder = (at) => {
        let low = 0, high = starts.length - 1;
        while (low < high) {
            const middle = (low + high + 1) >> 1;
            if (starts[middle] <= at) low = middle; else high = middle - 1;
        }
        return low;
    };
    // Servo non dice dove si trova una parte di un testo. In un elemento alto la si stima.
    const height = (range) => {
        const node = range.startContainer, area = node.parentElement.getBoundingClientRect();
        return area.top + area.height * (range.startOffset + 0.5) / node.data.length;
    };
    const found = [];
    for (const match of parts.join("").matchAll(new RegExp(pattern, "giu"))) {
        const last = match.index + match[0].length - 1;
        const [first, end] = [holder(match.index), holder(last)];
        const range = document.createRange();
        range.setStart(nodes[first], match.index - starts[first]);
        range.setEnd(nodes[end], last + 1 - starts[end]);
        // Ciò che non si vede non è un risultato.
        const area = nodes[first].parentElement.getBoundingClientRect();
        if (area.width > 0 && area.height > 0) found.push({ at: match.index, range });
        if (found.length === MOST_FOUND) break;
    }
    if (!found.length) {
        if (selection) selection.removeAllRanges();
        return "0/0";
    }
    let from = -1;
    if (selection && selection.rangeCount) {
        const range = selection.getRangeAt(0);
        const index = nodes.indexOf(range.startContainer);
        if (index >= 0) from = starts[index] + range.startOffset;
    }
    let chosen;
    if (step === 2) {
        chosen = found.findLastIndex((other) => other.at < from);
        if (chosen < 0) chosen = found.length - 1;
    } else {
        chosen = found.findIndex((other) => (step === 1 ? other.at > from : other.at >= from));
        if (chosen < 0) chosen = 0;
    }
    const range = found[chosen].range;
    if (selection) {
        selection.setBaseAndExtent(range.startContainer, range.startOffset, range.endContainer, range.endOffset);
    }
    // Anche dentro a un elemento che scorre per conto suo.
    const isSeen = () => height(range) > 20 && height(range) < innerHeight - 20;
    if (!isSeen()) {
        range.startContainer.parentElement.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    }
    if (!isSeen()) {
        scrollBy({ top: height(range) - innerHeight / 2, behavior: "instant" });
    }
    return (chosen + 1) + "/" + found.length;
})
