# coverage

Small PDFs made by hand so that every line of the reader runs on some page: a change that must move no page is
checked on the test pages, and a line no page runs is not checked at all. Each file is made for code that no other
test PDF reached when it was made.

The files are written with pikepdf from content streams of their own, two of them byte by byte; the text
is in Helvetica, which pdfium draws from its own fonts, except where a file says otherwise.

| | |
|---|---|
| File | What it holds, and what of the reader it runs |
| `links that go nowhere.pdf` | link annotations of each kind of action over a line each: a named action, JavaScript, an empty address, an address in Latin-1, a jump to page 99 of a 2-page file, a launch without a file, a jump into another file, a plain address. A link whose action is none of those the reader reads has no target (page_links). |
| `an accent on a dotless letter.pdf` | »ʄ« (a dotless j with stroke and hook) with an acute accent drawn as a glyph of its own over it, a point above the letter's baseline, as TeX sets accents; a ToUnicode gives the letter and the accent their characters. Unicode has no j with stroke and hook, so the letter takes the mark as it is (marks_on_letters). |
| `a turned list with drawn bullets.pdf` | a list of three items set at a slant of 15°, each with a square drawn before it as its bullet, and one set up the page: a drawn bullet on a turned line stands in the line's frame (turned_blocks). |
| `a title between two tables.pdf` | two tables of three columns with a title centred over them between the two, across their gutters; the content stream writes the lower table first, then the title, then the upper table: the title ends the table above it (regions_of). |
| `glyphs named by the font program.pdf` | two CFF fonts made with fontTools and embedded bare (FontFile3, Type1C), in a simple font with no Encoding and no ToUnicode: pdfium cannot give all their codes a character, and the reader reads the names the font's own encoding gives them (glyph_names). The first has glyphs of its own names (»zeta.alt«, »f_l_x«, »g17«, ...) in an encoding of a range and a supplement, a glyph whose charstring is empty and one whose first operator is rlineto; in the second, one glyph's charstring breaks off inside a number, so the program cannot be read to its end. |
| `catalog without pages, no trailer.pdf` | a 3-page file whose catalog has lost its /Pages, cut before its cross-reference table: pdfium refuses it - no output, and a line on stderr that says the file is damaged and cannot be read (opened). |
| `object stream broken, no trailer.pdf` | a 6-page file whose objects are in an object stream, 8 bytes in the middle of its compressed data changed, cut before its startxref: pdfium refuses it - no output, and a line on stderr that says the file is damaged and cannot be read (opened). |
| `links whose targets are code.pdf` | five lines, each under a link annotation with a URI action: an address (https), and four whose target is code - `JavaScript:` in mixed case, `data:`, `vbscript:`, and `javascript:` after a space: a target that is code is written as `data-href`, and the link has no `href` (is_code). |
| `a font name with a line break.pdf` | a line in a font whose name holds a line break, the end of a CSS rule, a quote and a backslash: in the document's `<style>` the name is one CSS string, the line break written as `\a ` (font_of). |
| `four pages, each word in a font of its own.pdf` | four pages of 40 lines, »Page n, line m:« and nine words, each piece in a font dictionary of its own: 400 a page, all Helvetica, 1,600 in the file (pikepdf, each font an indirect object). Read in one process, as a run over many files reads it, the pages before page 4 have used 1,200 fonts, more than FONTS_HELD, and page 4 is read in the document opened anew (Reader::read); the file reads byte for byte as it does with the opening anew turned off (checked when it was made). |
| `strikes stroked thick.pdf` | four lines, each with »these words« struck by a line drawn its own way: stroked 2 pt wide as a plain line; drawn to its end and back and filled and stroked 2 pt wide, in red, as the strikes of a form marked up for a filing are drawn; a rectangle of no height, filled and stroked 2 pt wide; and drawn to its end and back, filled and stroked 0.5 pt wide. A fill of a path that encloses no area paints nothing (Reads::draw_mode, encloses_nothing), a line drawn back over itself is one line, and a line stroked thicker than a rule's box allows may decorate text (drawn_objects, Drawing.lines). Written with pikepdf; the strikes are placed by Helvetica's widths as pymupdf gives them. |

What no PDF reaches was checked by other means when the files were made: the reader's failure paths (a page whose
reading fails, the copy of the process a page is drawn in failing, an image that cannot be drawn) by making the
function in question fail, and the command line's calls (the image call, a wrong page or box, a file that is
missing, empty or no PDF) by calling it.
