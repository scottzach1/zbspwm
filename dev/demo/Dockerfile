# What dev/demo/record.sh needs: river, and programs to show in it.
FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334
RUN pacman -Sy --noconfirm archlinux-keyring \
	&& pacman -Su --noconfirm river wtype wlr-randr jq foot waybar swaybg wf-recorder bat tree ttf-jetbrains-mono \
	&& pacman -Scc --noconfirm \
	&& useradd --create-home demo
USER demo
