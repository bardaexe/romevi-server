# clothing-names

`item-names-from-dump.py` reads the clothing item names (`garment_*`, `costume_*`) the game
registers at run time out of a full memory dump of the game, with each name's JOAAT hash, so that
a look's pieces can be named instead of given as bare numbers. Its own help says how to take the
dump and what it writes. Standard library only.

The names it writes are read from the game on your own machine: they are not part of this
repository, and its output (and any dump) is never committed.

    python -I tools/clothing-names/item-names-from-dump.py <game.dmp> -o item-names.tsv
    python -I -m unittest discover -s tools/clothing-names -p "test_*.py"
