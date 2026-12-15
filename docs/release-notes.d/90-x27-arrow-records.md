### Reduce repeated PyArrow metadata work

Within one dependency check, Pietto can reuse the parsing of identical
`RECORD` text. It still reads the installation records and checks the
version and file ownership of each module separately.
