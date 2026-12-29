#! /bin/sh

# Runs the release steps on a repository mounted at /opt/ao3-reader.
# Defaults to the steps of the `release` workflow.

set -e

cd /opt/ao3-reader

# The workflow adds the Kobo toolchain to $PATH; do the same here.
PATH="$(./kobo-toolchain.sh):${PATH}"
export PATH

if [ "$#" -eq 0 ]; then
	set -- ./build.sh ./dist.sh ./bundle.sh
fi

for script in "$@"; do
	printf '\n### %s\n' "${script}"
	"${script}"
done
