// <pdf> <target> <most characters>: writes the text, a heading before each page.
ObjC.import('PDFKit');
function run(argv) {
  const pdf = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (pdf.isNil()) return 'BROKEN';
  if (pdf.isLocked) return 'LOCKED';
  const most = Number(argv[2]);
  let text = '';
  for (let i = 0; i < pdf.pageCount && text.length <= most; i++) {
    const page = (ObjC.unwrap(pdf.pageAtIndex(i).string) || '').trim();
    if (page) text += '[Page ' + (i + 1) + ']\n' + page + '\n\n';
  }
  const written = $(text).writeToFileAtomicallyEncodingError(argv[1], true, $.NSUTF8StringEncoding, $());
  return written ? 'OK' : 'BROKEN';
}
