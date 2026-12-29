#! /bin/sh

# Installs the cross toolchain used to build the armhf (Kobo) binaries, and
# prints the directory that should be put in $PATH.
#
# The Kobo firmware ships an older glibc than the ones targeted by the cross
# compilers packaged by current distributions, so the (ancient) Linaro 4.9
# toolchain is still used - it links against glibc 2.17. Linaro has retired its
# release server (releases.linaro.org now redirects to an HTML page), so the
# archive is fetched from one of the Armbian mirrors that still host it, and
# checked against a pinned hash. (wget stalls on some of these mirrors, hence
# curl.)
set -e

archive="gcc-linaro-4.9.4-2017.01-x86_64_arm-linux-gnueabihf"
sha256="22914118fd963f953824b58107015c6953b5bbdccbdcf25ad9fd9a2f9f11ac07"
# The first entry redirects to a mirror chosen by geo-location.
mirrors="
	https://dl.armbian.com/_toolchain/
	https://mirrors.tuna.tsinghua.edu.cn/armbian-releases/_toolchain/
	https://mirrors.aliyun.com/armbian-releases/_toolchain/
"

root=$(cd "$(dirname "$0")" && pwd)
prefix="${KOBO_TOOLCHAIN_DIR:-${root}/kobo-build}"
mkdir -p "${prefix}"

if ! [ -x "${prefix}/${archive}/bin/arm-linux-gnueabihf-gcc" ]; then
	cd "${prefix}"
	downloaded=false
	for mirror in ${mirrors}; do
		printf 'Downloading %s%s.\n' "${mirror}" "${archive}.tar.xz" 1>&2
		if curl --fail --location --silent --show-error --retry 2 --max-time 600 \
				--output "${archive}.tar.xz" "${mirror}${archive}.tar.xz"; then
			downloaded=true
			break
		fi
		rm -f "${archive}.tar.xz"
	done
	${downloaded} || { printf 'Could not download the Kobo toolchain.\n' 1>&2; exit 1; }

	printf '%s  %s\n' "${sha256}" "${archive}.tar.xz" | sha256sum --check --strict 1>&2
	# --no-same-owner keeps the files owned by the invoking user.
	tar --no-same-owner -xf "${archive}.tar.xz"
	rm "${archive}.tar.xz"
fi

printf '%s\n' "${prefix}/${archive}/bin"
