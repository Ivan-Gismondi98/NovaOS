#!/bin/bash
# QEMU vero con uscita pa al posto di wav; il suono viene azzerato da spia.so
a=(); for x in "$@"; do case "$x" in wav,id=audio0,*) x="pa,id=audio0,server=unix:/mnt/wslg/PulseServer,out.frequency=48000,out.channels=2,out.format=s16$EXTRA";; esac; a+=("$x"); done
LD_PRELOAD=$SPIAD/spia.so SPIA=$SPIAO/pa.txt exec qemu-system-x86_64 "${a[@]}" -trace 'virtio_snd_handle_tx_xfer' -trace 'audio_timer_*' -trace 'virtio_snd_handle_pcm_start_stop' -D $SPIAO/traccia.txt
