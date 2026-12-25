#include <R_ext/Rdynload.h>
#include <R_ext/Visibility.h>

extern void R_init_bedrockbio_extendr(DllInfo *info);

void attribute_visible R_init_bedrockbio(DllInfo *info) {
    R_init_bedrockbio_extendr(info);
}
