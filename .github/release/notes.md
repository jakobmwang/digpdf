```sh
uvx digpdf report.pdf > report.html
npx digpdf report.pdf > report.html
```

digpdf also runs in the browser at https://digpdf.com with no sign-up and no uploads. Files never leave the device.

## Output format

- Detected headings are written as `<h1>` to `<h6>`, ranked by style size.
- Running headers and footers are written as `<header>` and `<footer>`.
- Text-only blocks are written as `<p>`. Other blocks remain `<div>`.
- Cells in detected table header rows are written as `<th>`.
- Embedded OCR text overlaid on scanned images is extracted with structure inside one element with a `data-ocr` attribute per scan. The `data-ocr` value is the scan's bounding box.

## Removed

- Support for Word, Excel, and PowerPoint files, added in 0.4.0, is removed. Passing one returns the same error as any other non-PDF file.
- The `data-name` attribute and the Office values of `data-hidden` are removed.

## Licence

The licence now allows using, modifying, and redistributing the distributed packages, including for commercial use, provided the licence and `THIRD-PARTY-NOTICES.txt` accompany every copy. Previously, redistribution was limited to unmodified copies.

## Improved extraction

### Running headers and footers

- Lines repeating at the same position across pages are detected before page extraction and written as `<header>` or `<footer>`, regardless of their stored order in the file.
- Page counters, side tabs, and repeated columns beside the text are recognised.
- Notes at the bottom of a page are kept separate from `<footer>`.

### Lists and tables

- Row structure determines whether a region is extracted as a list or a table.
- Consecutive numbered headings stay headings instead of becoming a table.
- List markers inside ruled cells no longer split those cells.
- Bullet lists inside grid cells are extracted as tables.
- Images no longer break or merge lists and tables incorrectly. A table or list does not continue across an image between its rows, an image indented under a list item's text ends the list, a column of images in a grid is read as a table column, and a rule between two images keeps them separate.
- A table containing only single list items is written as text.

### Table headers

- Header blocks are split at the table's column gutters, with each piece placed over its column.
- A title centred over the full table, including header columns and not only value columns, is recognised as that table's title.
- A heading under a rule across a table stays a row of that table.

### Scans

- Ink on a scanned page outside text areas is treated as a drawing, so diagrams, photos, and structures become figures.

### Line numbers

- Numbering of every fifth line and line numbers in justified monospace text are recognised as line numbers, so that text is not read as a table.

### Text

- Symbol fonts (Symbol and Wingdings 1 to 3) map to the characters they display.
- Italic styling is read from the font program.
- A line break between touching glyphs no longer ends a word.
- Improved handling of soft hyphens, multi-segment underlines, hyphenated words on hanging indents, spacing between single-line paragraphs, and fonts that draw no glyphs.
