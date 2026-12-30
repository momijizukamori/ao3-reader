#! /bin/sh

set -e

# Wrap the `dist` tree into an installable archive: unzipping it at the root of
# a Kobo device drops the reader into `.adds/ao3reader`, with its NickelMenu
# menu entry in `.adds/nm/`.
#
# NickelMenu itself is deliberately *not* bundled: it's a third-party
# application the reader doesn't need, and `.adds/nm/` is inert without it.
# Shipping the menu entry means the launcher shows up as soon as NickelMenu is
# installed, with no manual copying.

[ -d dist ] || ./dist.sh

rm -Rf bundle

AO3R_VERSION=$(cargo pkgid -p ao3reader | cut -d '#' -f 2)

mkdir -p bundle/.adds/nm
cp contrib/NickelMenu/* bundle/.adds/nm/
mv dist bundle/.adds/ao3reader

(
	cd bundle || exit 1
	zip -rq "../ao3reader-${AO3R_VERSION}.zip" .adds
)

rm -Rf bundle

printf 'Created ao3reader-%s.zip.\n' "$AO3R_VERSION"
