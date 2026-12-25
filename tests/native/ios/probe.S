.section .text.rd_frame,"ax",%progbits
.p2align 4
.global rd_frame
.hidden rd_frame
.type rd_frame, %function
rd_frame:
.incbin "frame.bin"
.size rd_frame, .-rd_frame
.section .note.GNU-stack,"",%progbits
