#pragma once
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrMonitors ArmrMonitors;
typedef enum ArmrMonitorResult {
    ARMR_MONITOR_INVALID=0, ARMR_MONITOR_ACQUIRED=1, ARMR_MONITOR_WAITING=2,
    ARMR_MONITOR_LIMIT=3, ARMR_MONITOR_NOT_OWNER=4
} ArmrMonitorResult;
ArmrMonitors* armr_monitors_create(void);
void armr_monitors_destroy(ArmrMonitors*);
int32_t armr_monitor_enter(const ArmrMonitors*,uint64_t,uint64_t);
int32_t armr_monitor_wait(const ArmrMonitors*,uint64_t,uint64_t);
int32_t armr_monitor_exit(const ArmrMonitors*,uint64_t,uint64_t);
int32_t armr_monitor_abandon(const ArmrMonitors*,uint64_t,uint64_t);
uint64_t armr_monitor_detach_one(const ArmrMonitors*,uint64_t);
int32_t armr_monitor_retains(const ArmrMonitors*,uint64_t);
int32_t armr_monitors_empty(const ArmrMonitors*);
#ifdef __cplusplus
}
#endif
