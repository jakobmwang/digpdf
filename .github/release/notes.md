Improvements:

- Tables separated by a line of text are no longer merged into one table.
- Titles, units, and introductory sentences above a table are no longer included as table rows.
- Header row detection is improved, including headers with years or text above numeric columns.
- Header column spans follow the lines drawn under the headers, and multi-line headers are kept in one cell.
- Tables with horizontal lines that are split at each column are detected as grids.
- Tables stored column by column in the PDF are extracted in the correct row order.
- Currency symbols are kept in the same cell as their amounts.
- Wrapped row labels are kept in one cell, and group headings get their own row.
- Text with almost no contrast to its background, such as `#fafafa` on white, is marked with `data-hidden="samecolour"`.
- Plain text is only detected as a heading if it is larger than the body text.
- Fixed merged table columns on Chinese pages with a page number in the footer.
- Fixed merged numbers from adjacent columns in right-to-left tables.
