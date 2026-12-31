#!/bin/sh
# libasound parses ALSA_CONFIG_PATH as a list; even a quoted shell
# variable cannot make a filename containing spaces one list element.
# Use a mode-0600, per-launch, space-free copy of the owned config.
armr_headless_alsa() {
    armr_alsa_tmp=$(mktemp /tmp/armr-alsa.XXXXXXXX) || return 1
    trap 'rm -f -- "$armr_alsa_tmp"' 0
    if ! cat -- "$1" > "$armr_alsa_tmp"; then
        rm -f -- "$armr_alsa_tmp"
        return 1
    fi
    ALSA_CONFIG_PATH=$armr_alsa_tmp
    export ALSA_CONFIG_PATH
}
