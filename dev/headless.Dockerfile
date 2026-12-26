# Everything that dev/headless.sh needs, for running it on GitHub. The image and
# the package date are fixed. To update river, change both.
FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334
RUN echo 'Server=https://archive.archlinux.org/repos/2026/12/25/$repo/os/$arch' >/etc/pacman.d/mirrorlist \
	&& pacman -Syyuu --noconfirm river foot wtype wlr-randr grim jq bspwm ttf-dejavu \
	&& pacman -Scc --noconfirm \
	&& useradd --create-home tester
USER tester
ENV ZBSPWM_BUILT=1
