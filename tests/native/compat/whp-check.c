// Read-only capability check. Does not create a partition, VM, or guest.
#include <windows.h>
#include <winhvplatform.h>
#include <stdio.h>
int main(void) {
    WHV_CAPABILITY value = {0};
    UINT32 written = 0;
    HRESULT hr = WHvGetCapability(WHvCapabilityCodeHypervisorPresent,
        &value, sizeof value, &written);
    if (FAILED(hr) || written < sizeof value.HypervisorPresent) {
        printf("WHP query failed hr=0x%08lx bytes=%u\n", (unsigned long)hr, written);
        return 1;
    }
    printf("WHP HypervisorPresent=%d bytes=%u\n", !!value.HypervisorPresent, written);
    return value.HypervisorPresent ? 0 : 2;
}
