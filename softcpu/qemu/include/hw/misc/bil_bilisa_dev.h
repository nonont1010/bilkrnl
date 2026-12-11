/*
 * QEMU type header for -device bil-bilisa.
 * Named _dev so it does not collide with the C model's bil_bilisa.h.
 */
#ifndef HW_MISC_BIL_BILISA_DEV_H
#define HW_MISC_BIL_BILISA_DEV_H

#include "hw/sysbus.h"
#include "qom/object.h"

#define TYPE_BIL_BILISA "bil-bilisa"

OBJECT_DECLARE_SIMPLE_TYPE(BilBilisaState, BIL_BILISA)

#endif /* HW_MISC_BIL_BILISA_DEV_H */
