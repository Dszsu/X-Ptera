// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * xptera_wmi.c - ACPI WMI / EC platform driver for Mechrevo YiLong 16X (BYD platform)
 *
 * Targets Ubuntu 26.04 (Linux 7.0+) and Linux 6.14+ kernels.
 * Exposes:
 *   - Standard platform_profile (quiet / balanced / performance / custom)
 *   - Standard hwmon ("xptera": CPU/GPU temp, CPU/GPU fan RPM & hardware ceiling)
 *   - Hardware hotkey WMI event notifications (mode switch, camera, mic mute)
 *   - Sysfs control attributes for X-Ptera (xptera-cli / XPtera)
 */

#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/acpi.h>
#include <linux/bits.h>
#include <linux/delay.h>
#include <linux/device.h>
#include <linux/dmi.h>
#include <linux/hwmon.h>
#include <linux/init.h>
#include <linux/input.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/platform_profile.h>
#include <linux/slab.h>
#include <linux/string.h>
#include <linux/sysfs.h>
#include <linux/types.h>
#include <linux/unaligned.h>
#include <linux/version.h>
#include <linux/wmi.h>

#define XPTERA_WMI_METHOD_GUID       "3161C7C3-489F-4074-82AE-538101CCE1C2"
#define XPTERA_WMI_MODE_EVENT_GUID   "ADA7EACB-96E1-4D5D-8A87-A055572ECC04"
#define XPTERA_WMI_CAMERA_EVENT_GUID "ADA7EACB-96E1-4D5D-8A87-A055572ECC05"
#define XPTERA_WMI_MIC_EVENT_GUID    "ADA7EACB-96E1-4D5D-8A87-A055572ECC06"

#define XPTERA_METHOD_DOMETHOD  1
#define XPTERA_METHOD_MEMIO     2
#define XPTERA_METHOD_SMI       4

#define XPTERA_EC_PORT_MAILBOX  0x0300
#define XPTERA_EC_PORT_INDEX    0x0302

#define XPTERA_WMI_FAIL         0x80000001u
#define XPTERA_WMI_INVALID      0xffffffffu

#define XPTERA_DOMETHOD_GET_SSID        1
#define XPTERA_DOMETHOD_GET_EC_STATUS   2
#define XPTERA_DOMETHOD_GET_CPU_TEMP    3
#define XPTERA_DOMETHOD_GET_GPU_TEMP    4
#define XPTERA_DOMETHOD_GET_DGPU_STATUS 7
#define XPTERA_DOMETHOD_GET_CPU_FAN_RPM 8
#define XPTERA_DOMETHOD_GET_GPU_FAN_RPM 9
#define XPTERA_DOMETHOD_EN_MODE_EVT     12
#define XPTERA_DOMETHOD_EN_CAM_EVT      15
#define XPTERA_DOMETHOD_EN_MIC_EVT      18

enum xptera_event_kind {
	XPTERA_EVT_MODE = 1,
	XPTERA_EVT_CAMERA = 2,
	XPTERA_EVT_MIC = 3,
};

struct xptera_fan_step {
	u8 cpu_speed;
	u8 gpu_speed;
	u8 cpu_down;
	u8 cpu_up;
	u8 gpu_down;
	u8 gpu_up;
};

struct xptera_wmi_data {
	struct wmi_device *wdev;
	struct device *hwmon_dev;
	struct device *ppdev;
	struct input_dev *numlock_idev;
	struct mutex lock;

	bool ec_mailbox_dirty;
	char ec_version[8];
	u8 sku_id;
	char phase[16];
	u16 ssid;
	u16 cpu_max_rpm;
	u16 gpu_max_rpm;
};

struct xptera_event_data {
	enum xptera_event_kind kind;
	struct input_dev *idev;
};

static DEFINE_MUTEX(xptera_active_lock);
static struct xptera_wmi_data *xptera_active_data;

/* ---------------- Low-level BYDL ACPI WMI helpers ---------------- */

static int xptera_wmi_call_locked(struct xptera_wmi_data *data, u32 method_id,
				 const u8 packet[24], u32 *out_val)
{
	struct acpi_buffer in = {
		.length = 24,
		.pointer = (void *)packet,
	};
	struct acpi_buffer out = { ACPI_ALLOCATE_BUFFER, NULL };
	union acpi_object *obj;
	acpi_status status;
	u32 val;

	status = wmidev_evaluate_method(data->wdev, 0, method_id, &in, &out);
	if (ACPI_FAILURE(status))
		return -EIO;

	obj = out.pointer;
	if (!obj)
		return -ENODATA;

	if (obj->type == ACPI_TYPE_INTEGER) {
		val = (u32)obj->integer.value;
	} else if (obj->type == ACPI_TYPE_BUFFER && obj->buffer.length >= 4) {
		val = get_unaligned_le32(obj->buffer.pointer);
	} else {
		kfree(obj);
		return -EPROTO;
	}

	kfree(obj);

	if (val == XPTERA_WMI_FAIL || val == XPTERA_WMI_INVALID)
		return -EIO;

	if (out_val)
		*out_val = val;
	return 0;
}

static int xptera_domethod_locked(struct xptera_wmi_data *data, u32 cmd, u32 *out_val)
{
	u8 pkt[24] = { 'B', 'Y', 'D', 'L' };

	put_unaligned_le32(cmd, &pkt[4]);
	return xptera_wmi_call_locked(data, XPTERA_METHOD_DOMETHOD, pkt, out_val);
}

static int xptera_port_io_locked(struct xptera_wmi_data *data, u16 port, bool write,
				u8 index, u8 value, u32 *out_val)
{
	u8 pkt[24] = { 'B', 'Y', 'D', 'L' };

	put_unaligned_le32(port, &pkt[4]);
	pkt[12] = 1; /* Port index I/O */
	pkt[13] = write ? 1 : 0;
	pkt[14] = 8; /* 8-bit width */
	pkt[15] = index;
	pkt[16] = value;

	return xptera_wmi_call_locked(data, XPTERA_METHOD_MEMIO, pkt, out_val);
}

static int xptera_smi_locked(struct xptera_wmi_data *data, u32 cmd, bool write,
			    u8 value, u32 *out_val)
{
	u8 pkt[24] = { 'B', 'Y', 'D', 'L' };

	put_unaligned_le32(cmd, &pkt[4]);
	pkt[12] = write ? 1 : 0;
	pkt[13] = 0;
	pkt[16] = value;

	return xptera_wmi_call_locked(data, XPTERA_METHOD_SMI, pkt, out_val);
}

static int xptera_index_read_locked(struct xptera_wmi_data *data, u8 index, u8 *val)
{
	u32 raw = 0;
	int ret;

	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_INDEX, false, index, 0, &raw);
	if (ret)
		return ret;
	if (raw > 0xff)
		return -ERANGE;
	*val = (u8)raw;
	return 0;
}

static int xptera_index_write_locked(struct xptera_wmi_data *data, u8 index, u8 val)
{
	return xptera_port_io_locked(data, XPTERA_EC_PORT_INDEX, true, index, val, NULL);
}

static int xptera_ec_read_locked(struct xptera_wmi_data *data, u8 addr, u8 *val)
{
	u32 raw = 0;
	bool ready = false;
	int attempt, ret;

	if (data->ec_mailbox_dirty) {
		if (xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, false, 148, 0, &raw) == 0 &&
		    raw == 131) {
			xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 148, 128, NULL);
		}
	}

	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 148, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 146, 1, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 144, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 145, addr, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 147, 160, NULL);
	if (ret)
		return ret;

	for (attempt = 0; attempt < 25; attempt++) {
		if (xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, false, 147, 0, &raw) == 0 &&
		    raw == 0) {
			ready = true;
			break;
		}
		usleep_range(500, 1200);
	}
	data->ec_mailbox_dirty = !ready;

	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, false, 160, 0, &raw);
	if (ret)
		return ret;
	if (raw > 0xff)
		return -ERANGE;
	*val = (u8)raw;
	return 0;
}

static int xptera_ec_write_locked(struct xptera_wmi_data *data, u8 addr, u8 val)
{
	u32 raw = 0;
	int attempt, ret;

	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 148, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 145, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 146, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 146, 1, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 144, 0, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 145, addr, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 160, val, NULL);
	if (ret)
		return ret;
	ret = xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, true, 147, 161, NULL);
	if (ret)
		return ret;

	for (attempt = 0; attempt < 15; attempt++) {
		if (xptera_port_io_locked(data, XPTERA_EC_PORT_MAILBOX, false, 147, 0, &raw) == 0 &&
		    raw == 0)
			break;
		usleep_range(500, 1200);
	}
	return 0;
}

/* Mark EC eFlash NVRAM dirty (XRAM[0x08D0] = 0x78) for persistence on sleep/shutdown/mode-change */
static int xptera_notify_ec_locked(struct xptera_wmi_data *data)
{
	return xptera_ec_write_locked(data, 191, 120);
}

/* Wait for EC to clear BRAM[18] (0x2212) after a 0x9B/0x9C fan-table command */
static void xptera_wait_index_cmd_done_locked(struct xptera_wmi_data *data)
{
	u8 cmd = 0;
	int attempt;

	for (attempt = 0; attempt < 25; attempt++) {
		if (xptera_index_read_locked(data, 18, &cmd) == 0 && cmd == 0)
			return;
		usleep_range(500, 1200);
	}
}

/* Read exact 16-bit RPM via DSDT DoMethod(8)/(9) (BRAM[0x62..0x65]), fallback to EC[8]/[9] * 100 */
static int xptera_read_fan_rpm_locked(struct xptera_wmi_data *data, int channel, u16 *rpm_out)
{
	u32 raw = 0;
	u8 byte = 0;
	int ret;

	if (xptera_domethod_locked(data,
				  channel == 0 ? XPTERA_DOMETHOD_GET_CPU_FAN_RPM :
						 XPTERA_DOMETHOD_GET_GPU_FAN_RPM,
				  &raw) == 0 &&
	    raw <= 20000) {
		*rpm_out = (u16)raw;
		return 0;
	}

	ret = xptera_ec_read_locked(data, channel == 0 ? 8 : 9, &byte);
	if (ret)
		return ret;
	*rpm_out = (u16)byte * 100;
	return 0;
}

/* ---------------- Higher-level EC logic (verified against EC 01.09 firmware) ---------------- */

/*
 * Match official Wmi.SetFanFullMode: set EC[65]=1 and pre-seed live PWM duty
 * registers EC[76]/EC[77] so fans jump immediately to full speed instead of
 * ramping +1 PWM step/tick from idle.
 */
static int xptera_set_quick_cool_locked(struct xptera_wmi_data *data, bool enabled)
{
	u8 mode = 1, cpu_pwm = 132, gpu_pwm = 141;
	int ret;

	if (!enabled)
		return xptera_ec_write_locked(data, 65, 0);

	if (xptera_index_read_locked(data, 96, &mode) == 0) {
		switch (mode) {
		case 0:
		case 4:
			cpu_pwm = 110;
			gpu_pwm = 110;
			break;
		case 2:
		case 3:
			cpu_pwm = 156;
			gpu_pwm = 176;
			break;
		default:
			cpu_pwm = 132;
			gpu_pwm = 141;
			break;
		}
	}

	ret = xptera_ec_write_locked(data, 65, 1);
	if (ret)
		return ret;
	ret = xptera_ec_write_locked(data, 76, cpu_pwm);
	if (ret)
		return ret;
	return xptera_ec_write_locked(data, 77, gpu_pwm);
}

static u8 xptera_safe_mode_for_power(u8 req, bool ac_online)
{
	if (ac_online) {
		if (req == 4)
			return 0;
		if (req == 5)
			return 1;
		return req <= 3 ? req : 1;
	}
	/* On battery: only QuietBattery (4) and BalancedBattery (5) are permitted */
	return (req == 0 || req == 4) ? 4 : 5;
}

static int xptera_set_mode_locked(struct xptera_wmi_data *data, u8 req_mode)
{
	u8 pwr_flags = 0, flags112 = 0;
	bool ac_online = true;
	u8 safe_mode;
	int ret;

	if (xptera_ec_read_locked(data, 15, &pwr_flags) == 0)
		ac_online = (pwr_flags & 0x10) != 0;

	safe_mode = xptera_safe_mode_for_power(req_mode, ac_online);

	/* Write active mode to BRAM[96] (0x2260) and mark eFlash dirty; BRAM[112] is unused in EC 01.09 */
	ret = xptera_index_write_locked(data, 96, safe_mode);
	if (ret)
		return ret;
	ret = xptera_notify_ec_locked(data);
	if (ret)
		return ret;

	/* Match official Page1VM.ModeChange: re-seed Quick Cool PWM duty after mode switch */
	{
		u8 qcool = 0;

		if (xptera_index_read_locked(data, 102, &qcool) == 0 && qcool == 1)
			xptera_set_quick_cool_locked(data, true);
	}

	/* Clear custom overheat-cutoff (bit 4) & fan sensitivity (bit 5) when leaving Custom mode */
	if (safe_mode != 3 && xptera_ec_read_locked(data, 112, &flags112) == 0) {
		u8 cleaned = flags112 & ~0x30;

		if (cleaned != flags112) {
			xptera_ec_write_locked(data, 112, cleaned);
			xptera_notify_ec_locked(data);
		}
	}
	return 0;
}

static int xptera_read_fan_curve_locked(struct xptera_wmi_data *data, u8 mode,
				       struct xptera_fan_step steps[10])
{
	int group_idx, attempt, offset, ret;

	memset(steps, 0, sizeof(struct xptera_fan_step) * 10);

	for (group_idx = 0; group_idx < 4; group_idx++) {
		u8 group_base = (u8)(group_idx * 3);
		int count = min(3, 10 - group_idx * 3);
		u8 prev_cpu = group_idx == 0 ? 0 : steps[group_idx * 3 - 1].cpu_speed;
		u8 prev_gpu = group_idx == 0 ? 0 : steps[group_idx * 3 - 1].gpu_speed;

		for (attempt = 0; attempt < 3; attempt++) {
			struct xptera_fan_step batch[3];
			bool monotonic = true;
			u8 last_cpu = prev_cpu;
			u8 last_gpu = prev_gpu;

			ret = xptera_index_write_locked(data, 19, mode);
			if (ret)
				return ret;
			ret = xptera_index_write_locked(data, 20, group_base);
			if (ret)
				return ret;
			ret = xptera_index_write_locked(data, 18, 155);
			if (ret)
				return ret;

			xptera_wait_index_cmd_done_locked(data);

			for (offset = 0; offset < count; offset++) {
				u8 base = (u8)(48 + offset * 9);
				struct xptera_fan_step s = { 0 };
				int abs_step = group_idx * 3 + offset;

				ret = xptera_index_read_locked(data, base, &s.cpu_speed);
				if (ret)
					return ret;
				ret = xptera_index_read_locked(data, base + 1, &s.gpu_speed);
				if (ret)
					return ret;
				ret = xptera_index_read_locked(data, base + 3, &s.cpu_down);
				if (ret)
					return ret;
				ret = xptera_index_read_locked(data, base + 4, &s.cpu_up);
				if (ret)
					return ret;
				ret = xptera_index_read_locked(data, base + 5, &s.gpu_down);
				if (ret)
					return ret;
				ret = xptera_index_read_locked(data, base + 6, &s.gpu_up);
				if (ret)
					return ret;

				if (abs_step > 0 && (s.cpu_speed < last_cpu || s.gpu_speed < last_gpu))
					monotonic = false;
				last_cpu = s.cpu_speed;
				last_gpu = s.gpu_speed;
				batch[offset] = s;
			}
			xptera_index_write_locked(data, 25, 0);

			for (offset = 0; offset < count; offset++)
				steps[group_idx * 3 + offset] = batch[offset];

			if (monotonic || attempt == 2)
				break;
		}
	}
	return 0;
}

static int xptera_write_fan_curve_locked(struct xptera_wmi_data *data,
					const struct xptera_fan_step steps[10])
{
	int step, k, ret;
	u8 dummy;

	for (step = 0; step < 10; step++) {
		u8 bytes[9] = {
			steps[step].cpu_speed,
			steps[step].gpu_speed,
			0,
			steps[step].cpu_down,
			steps[step].cpu_up,
			steps[step].gpu_down,
			steps[step].gpu_up,
			0,
			0,
		};

		ret = xptera_index_write_locked(data, 20, (u8)step);
		if (ret)
			return ret;
		for (k = 0; k < 9; k++) {
			ret = xptera_index_write_locked(data, (u8)(48 + k), bytes[k]);
			if (ret)
				return ret;
		}
		ret = xptera_index_write_locked(data, 25, 0);
		if (ret)
			return ret;
		ret = xptera_index_write_locked(data, 18, 156);
		if (ret)
			return ret;
		xptera_wait_index_cmd_done_locked(data);
		xptera_index_read_locked(data, 25, &dummy);
	}
	/* Trigger 0x829C once after all 10 steps are written to reload live Custom fan RAM */
	return xptera_ec_write_locked(data, 201, 121);
}

/* ---------------- Standard Linux platform_profile ---------------- */

#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 14, 0)

static int xptera_profile_probe(void *drvdata, unsigned long *choices)
{
	set_bit(PLATFORM_PROFILE_LOW_POWER, choices);
	set_bit(PLATFORM_PROFILE_BALANCED, choices);
	set_bit(PLATFORM_PROFILE_PERFORMANCE, choices);
	set_bit(PLATFORM_PROFILE_CUSTOM, choices);
	return 0;
}

static int xptera_profile_get(struct device *dev, enum platform_profile_option *profile)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 code = 1;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_index_read_locked(data, 96, &code);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

	switch (code) {
	case 0:
	case 4:
		*profile = PLATFORM_PROFILE_LOW_POWER;
		break;
	case 1:
	case 5:
		*profile = PLATFORM_PROFILE_BALANCED;
		break;
	case 2:
		*profile = PLATFORM_PROFILE_PERFORMANCE;
		break;
	case 3:
		*profile = PLATFORM_PROFILE_CUSTOM;
		break;
	default:
		return -EINVAL;
	}
	return 0;
}

static int xptera_profile_set(struct device *dev, enum platform_profile_option profile)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 req;
	int ret;

	switch (profile) {
	case PLATFORM_PROFILE_QUIET:
	case PLATFORM_PROFILE_LOW_POWER:
		req = 0;
		break;
	case PLATFORM_PROFILE_BALANCED:
		req = 1;
		break;
	case PLATFORM_PROFILE_PERFORMANCE:
		req = 2;
		break;
	case PLATFORM_PROFILE_CUSTOM:
		req = 3;
		break;
	default:
		return -EOPNOTSUPP;
	}

	mutex_lock(&data->lock);
	ret = xptera_set_mode_locked(data, req);
	mutex_unlock(&data->lock);
	return ret;
}

static const struct platform_profile_ops xptera_profile_ops = {
	.probe = xptera_profile_probe,
	.profile_get = xptera_profile_get,
	.profile_set = xptera_profile_set,
};

#endif /* LINUX_VERSION_CODE >= 6.14 */

/* ---------------- Standard Linux hwmon ---------------- */

static const char *const xptera_temp_labels[] = { "CPU", "GPU" };
static const char *const xptera_fan_labels[] = { "CPU Fan", "GPU Fan" };

static umode_t xptera_hwmon_is_visible(const void *drvdata,
				      enum hwmon_sensor_types type,
				      u32 attr, int channel)
{
	if (type == hwmon_temp && (attr == hwmon_temp_input || attr == hwmon_temp_label))
		return 0444;
	if (type == hwmon_fan &&
	    (attr == hwmon_fan_input || attr == hwmon_fan_max || attr == hwmon_fan_label))
		return 0444;
	return 0;
}

static int xptera_hwmon_read(struct device *dev, enum hwmon_sensor_types type,
			    u32 attr, int channel, long *val)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u32 raw = 0;
	int ret = 0;

	if (type == hwmon_temp && attr == hwmon_temp_input) {
		mutex_lock(&data->lock);
		ret = xptera_domethod_locked(data,
					    channel == 0 ? XPTERA_DOMETHOD_GET_CPU_TEMP :
							   XPTERA_DOMETHOD_GET_GPU_TEMP,
					    &raw);
		mutex_unlock(&data->lock);
		if (ret)
			return ret;
		*val = (long)(raw & 0xff) * 1000L;
		return 0;
	}

	if (type == hwmon_fan && attr == hwmon_fan_input) {
		u16 rpm = 0;

		mutex_lock(&data->lock);
		ret = xptera_read_fan_rpm_locked(data, channel, &rpm);
		mutex_unlock(&data->lock);
		if (ret)
			return ret;
		*val = (long)rpm;
		return 0;
	}

	if (type == hwmon_fan && attr == hwmon_fan_max) {
		*val = channel == 0 ? data->cpu_max_rpm : data->gpu_max_rpm;
		return 0;
	}

	return -EOPNOTSUPP;
}

static int xptera_hwmon_read_string(struct device *dev, enum hwmon_sensor_types type,
				   u32 attr, int channel, const char **str)
{
	if (type == hwmon_temp && attr == hwmon_temp_label && channel < 2) {
		*str = xptera_temp_labels[channel];
		return 0;
	}
	if (type == hwmon_fan && attr == hwmon_fan_label && channel < 2) {
		*str = xptera_fan_labels[channel];
		return 0;
	}
	return -EOPNOTSUPP;
}

static const struct hwmon_ops xptera_hwmon_ops = {
	.is_visible = xptera_hwmon_is_visible,
	.read = xptera_hwmon_read,
	.read_string = xptera_hwmon_read_string,
};

static const struct hwmon_channel_info *const xptera_hwmon_info[] = {
	HWMON_CHANNEL_INFO(temp,
			   HWMON_T_INPUT | HWMON_T_LABEL,
			   HWMON_T_INPUT | HWMON_T_LABEL),
	HWMON_CHANNEL_INFO(fan,
			   HWMON_F_INPUT | HWMON_F_MAX | HWMON_F_LABEL,
			   HWMON_F_INPUT | HWMON_F_MAX | HWMON_F_LABEL),
	NULL
};

static const struct hwmon_chip_info xptera_hwmon_chip_info = {
	.ops = &xptera_hwmon_ops,
	.info = xptera_hwmon_info,
};

/* ---------------- Sysfs control attributes ---------------- */

static ssize_t machine_info_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u32 ec_st = 0, dgpu_st = 0;

	mutex_lock(&data->lock);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_EC_STATUS, &ec_st);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_DGPU_STATUS, &dgpu_st);
	mutex_unlock(&data->lock);

	return sysfs_emit(buf, "ec_version=%s\nsku_id=%u\nphase=%s\nssid=%u\nec_online=%u\ndgpu_online=%u\n",
			  data->ec_version, data->sku_id, data->phase, data->ssid,
			  ec_st == 1 ? 1 : 0, dgpu_st == 1 ? 1 : 0);
}
static DEVICE_ATTR_RO(machine_info);

static ssize_t telemetry_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u32 cpu_t = 0, gpu_t = 0, dgpu_st = 0;
	u16 cpu_rpm = 0, gpu_rpm = 0;
	u8 mode = 1, qcool = 0, pwr_flags = 0;
	bool charge_mode = true;

	mutex_lock(&data->lock);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_CPU_TEMP, &cpu_t);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_GPU_TEMP, &gpu_t);
	xptera_read_fan_rpm_locked(data, 0, &cpu_rpm);
	xptera_read_fan_rpm_locked(data, 1, &gpu_rpm);
	xptera_index_read_locked(data, 96, &mode);
	xptera_index_read_locked(data, 102, &qcool);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_DGPU_STATUS, &dgpu_st);
	if (xptera_ec_read_locked(data, 15, &pwr_flags) == 0)
		charge_mode = (pwr_flags & 0x10) != 0;
	mutex_unlock(&data->lock);

	return sysfs_emit(buf, "%u %u %u %u %u %u %u %u %u %u\n",
			  cpu_t & 0xff, gpu_t & 0xff,
			  cpu_rpm, gpu_rpm,
			  data->cpu_max_rpm, data->gpu_max_rpm,
			  mode, qcool == 1 ? 1 : 0, dgpu_st == 1 ? 1 : 0,
			  charge_mode ? 1 : 0);
}
static DEVICE_ATTR_RO(telemetry);

static ssize_t performance_mode_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 mode = 0;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_index_read_locked(data, 96, &mode);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u\n", mode);
}

static ssize_t performance_mode_store(struct device *dev, struct device_attribute *attr,
				      const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 req;
	int ret;

	if (kstrtou8(buf, 10, &req) || req > 5)
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_set_mode_locked(data, req);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 14, 0)
	if (data->ppdev)
		platform_profile_notify(data->ppdev);
#endif
	return count;
}
static DEVICE_ATTR_RW(performance_mode);

static ssize_t quick_cool_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 val = 0;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_index_read_locked(data, 102, &val);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u\n", val == 1 ? 1 : 0);
}

static ssize_t quick_cool_store(struct device *dev, struct device_attribute *attr,
				const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	bool enabled;
	int ret;

	if (kstrtobool(buf, &enabled))
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_set_quick_cool_locked(data, enabled);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(quick_cool);

static ssize_t power_limits_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, spl = 0, sppt = 0, fppt = 0, tjmax = 0;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret)
		ret = xptera_ec_read_locked(data, 195, &spl);
	if (!ret)
		ret = xptera_ec_read_locked(data, 196, &sppt);
	if (!ret)
		ret = xptera_ec_read_locked(data, 197, &fppt);
	if (!ret)
		ret = xptera_ec_read_locked(data, 198, &tjmax);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

	return sysfs_emit(buf, "%u %u %u %u %u\n",
			  spl, sppt, fppt, tjmax, (flags & 0x10) ? 1 : 0);
}

static ssize_t power_limits_store(struct device *dev, struct device_attribute *attr,
				  const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	unsigned int spl, sppt, fppt, tjmax, tj_en;
	u8 flags = 0;
	int ret;

	if (sscanf(buf, "%u %u %u %u %u", &spl, &sppt, &fppt, &tjmax, &tj_en) != 5)
		return -EINVAL;
	if (spl < 25 || sppt < 25 || fppt < 30 || fppt > 200 || spl > sppt || sppt > fppt)
		return -EINVAL;
	if (tj_en) {
		if (tjmax < 86 || tjmax > 105)
			return -EINVAL;
	} else if (tjmax > 120) {
		return -EINVAL;
	}

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret) {
		flags = tj_en ? (flags | 0x10) : (flags & ~0x10);
		ret = xptera_ec_write_locked(data, 112, flags);
	}
	if (!ret && (tj_en || (tjmax >= 86 && tjmax <= 120)))
		ret = xptera_ec_write_locked(data, 198, (u8)tjmax);
	if (!ret)
		ret = xptera_ec_write_locked(data, 195, (u8)spl);
	if (!ret)
		ret = xptera_ec_write_locked(data, 196, (u8)sppt);
	if (!ret)
		ret = xptera_ec_write_locked(data, 197, (u8)fppt);
	if (!ret)
		ret = xptera_ec_write_locked(data, 199, 183);
	if (!ret)
		ret = xptera_notify_ec_locked(data);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(power_limits);

static ssize_t battery_health_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, code = 0;
	const char *label = "standard";
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret && (flags & 0x02))
		ret = xptera_ec_read_locked(data, 119, &code);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

	if (flags & 0x02) {
		if (code == 171)
			label = "balanced";
		else if (code == 118)
			label = "long-life";
	}
	return sysfs_emit(buf, "%s\n", label);
}

static ssize_t battery_health_store(struct device *dev, struct device_attribute *attr,
				    const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, code = 0;
	bool protect = false;
	int ret;

	if (sysfs_streq(buf, "standard")) {
		protect = false;
		code = 0;
	} else if (sysfs_streq(buf, "balanced")) {
		protect = true;
		code = 171;
	} else if (sysfs_streq(buf, "long-life") || sysfs_streq(buf, "long_life")) {
		protect = true;
		code = 118;
	} else {
		return -EINVAL;
	}

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret) {
		flags = protect ? (flags | 0x02) : (flags & ~0x02);
		ret = xptera_ec_write_locked(data, 112, flags);
	}
	if (!ret)
		ret = xptera_ec_write_locked(data, 119, code);
	if (!ret)
		ret = xptera_notify_ec_locked(data);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(battery_health);

static ssize_t usb_charging_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u32 raw = 0;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_smi_locked(data, 3, false, 0, &raw);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u\n", raw == 1 ? 1 : 0);
}

static ssize_t usb_charging_store(struct device *dev, struct device_attribute *attr,
				  const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	bool enabled;
	int ret;

	if (kstrtobool(buf, &enabled))
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_ec_write_locked(data, 78, enabled ? 2 : 0);
	if (!ret)
		ret = xptera_smi_locked(data, 3, true, enabled ? 1 : 0, NULL);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(usb_charging);

static ssize_t auto_power_on_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u\n", (flags & 0x04) ? 1 : 0);
}

static ssize_t auto_power_on_store(struct device *dev, struct device_attribute *attr,
				   const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	bool enabled;
	u8 flags = 0;
	int ret;

	if (kstrtobool(buf, &enabled))
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret) {
		flags = enabled ? (flags | 0x04) : (flags & ~0x04);
		ret = xptera_ec_write_locked(data, 112, flags);
	}
	if (!ret)
		ret = xptera_notify_ec_locked(data);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(auto_power_on);

static ssize_t gpu_mode_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 code = 0;
	int retries = 3, ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 192, &code);
	while (!ret && code > 3 && retries-- > 0)
		ret = xptera_ec_read_locked(data, 192, &code);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u\n", code);
}

static ssize_t gpu_mode_store(struct device *dev, struct device_attribute *attr,
			      const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 code;
	int ret;

	if (kstrtou8(buf, 10, &code) || (code != 0 && code != 1 && code != 3))
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_ec_write_locked(data, 192, code);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(gpu_mode);

static ssize_t fan_sensitivity_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, code = 0;
	const char *label = "default";
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret && (flags & 0x20))
		ret = xptera_ec_read_locked(data, 200, &code);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

	/* EC 01.09 (0x87E5/0x92F4) adds EC[200] directly to PWM duty/tick: 1=Slow, 3=Fast */
	if (flags & 0x20) {
		if (code == 1)
			label = "slow";
		else if (code == 3)
			label = "fast";
	}
	return sysfs_emit(buf, "%s\n", label);
}

static ssize_t fan_sensitivity_store(struct device *dev, struct device_attribute *attr,
				     const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, code = 0;
	bool custom = false;
	int ret;

	if (sysfs_streq(buf, "default")) {
		custom = false;
	} else if (sysfs_streq(buf, "slow")) {
		custom = true;
		code = 1;
	} else if (sysfs_streq(buf, "fast")) {
		custom = true;
		code = 3;
	} else {
		return -EINVAL;
	}

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret) {
		flags = custom ? (flags | 0x20) : (flags & ~0x20);
		ret = xptera_ec_write_locked(data, 112, flags);
	}
	if (!ret && custom)
		ret = xptera_ec_write_locked(data, 200, code);
	if (!ret)
		ret = xptera_notify_ec_locked(data);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(fan_sensitivity);

static ssize_t ec_sleep_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	u8 flags = 0, days = 3;
	int ret;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret)
		ret = xptera_ec_read_locked(data, 202, &days);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;
	return sysfs_emit(buf, "%u %u\n", (flags & 0x08) ? 1 : 0, days);
}

static ssize_t ec_sleep_store(struct device *dev, struct device_attribute *attr,
			      const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	unsigned int en, days;
	u8 flags = 0;
	int ret;

	/* EC 01.09 (0xD1C7) accepts 1..60 days (values outside 1..60 fall back to 3) */
	if (sscanf(buf, "%u %u", &en, &days) != 2 || (en && (days < 1 || days > 60)))
		return -EINVAL;

	mutex_lock(&data->lock);
	ret = xptera_ec_read_locked(data, 112, &flags);
	if (!ret && en)
		ret = xptera_ec_write_locked(data, 202, (u8)days);
	if (!ret) {
		flags = en ? (flags | 0x08) : (flags & ~0x08);
		ret = xptera_ec_write_locked(data, 112, flags);
	}
	if (!ret)
		ret = xptera_notify_ec_locked(data);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(ec_sleep);

static ssize_t fan_curve_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	struct xptera_fan_step steps[10];
	u8 mode = 1;
	int i, len = 0, ret;

	mutex_lock(&data->lock);
	ret = xptera_index_read_locked(data, 96, &mode);
	if (!ret)
		ret = xptera_read_fan_curve_locked(data, mode, steps);
	mutex_unlock(&data->lock);
	if (ret)
		return ret;

	for (i = 0; i < 10; i++) {
		len += sysfs_emit_at(buf, len, "%u %u %u %u %u %u\n",
				     steps[i].cpu_speed, steps[i].gpu_speed,
				     steps[i].cpu_down, steps[i].cpu_up,
				     steps[i].gpu_down, steps[i].gpu_up);
	}
	return len;
}

static ssize_t fan_curve_store(struct device *dev, struct device_attribute *attr,
			       const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	struct xptera_fan_step steps[10];
	const char *p = buf;
	int i, consumed, ret;

	for (i = 0; i < 10; i++) {
		unsigned int cs, gs, cd, cu, gd, gu;

		consumed = 0;
		if (sscanf(p, " %u %u %u %u %u %u%n",
			   &cs, &gs, &cd, &cu, &gd, &gu, &consumed) != 6 ||
		    consumed <= 0 ||
		    cs > 255 || gs > 255 || cd > 255 || cu > 255 || gd > 255 || gu > 255)
			return -EINVAL;
		steps[i].cpu_speed = (u8)cs;
		steps[i].gpu_speed = (u8)gs;
		steps[i].cpu_down = (u8)cd;
		steps[i].cpu_up = (u8)cu;
		steps[i].gpu_down = (u8)gd;
		steps[i].gpu_up = (u8)gu;
		p += consumed;
	}

	mutex_lock(&data->lock);
	ret = xptera_write_fan_curve_locked(data, steps);
	mutex_unlock(&data->lock);
	return ret ? ret : count;
}
static DEVICE_ATTR_RW(fan_curve);

static ssize_t toggle_numlock_store(struct device *dev, struct device_attribute *attr,
				    const char *buf, size_t count)
{
	struct xptera_wmi_data *data = dev_get_drvdata(dev);
	bool trigger;

	if (kstrtobool(buf, &trigger))
		return -EINVAL;
	if (!trigger)
		return count;
	if (!data->numlock_idev)
		return -ENODEV;

	mutex_lock(&data->lock);
	input_report_key(data->numlock_idev, KEY_NUMLOCK, 1);
	input_sync(data->numlock_idev);
	input_report_key(data->numlock_idev, KEY_NUMLOCK, 0);
	input_sync(data->numlock_idev);
	mutex_unlock(&data->lock);
	return count;
}
static DEVICE_ATTR_WO(toggle_numlock);

static ssize_t bios_serial_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	const char *sn = dmi_get_system_info(DMI_PRODUCT_SERIAL);

	if (!sn || !sn[0] || !strcasecmp(sn, "None") || !strcasecmp(sn, "Default string"))
		sn = dmi_get_system_info(DMI_BOARD_SERIAL);
	if (!sn || !sn[0] || !strcasecmp(sn, "None") || !strcasecmp(sn, "Default string"))
		return sysfs_emit(buf, "\n");
	return sysfs_emit(buf, "%s\n", sn);
}
static DEVICE_ATTR_RO(bios_serial);

static struct attribute *xptera_wmi_attrs[] = {
	&dev_attr_machine_info.attr,
	&dev_attr_bios_serial.attr,
	&dev_attr_telemetry.attr,
	&dev_attr_performance_mode.attr,
	&dev_attr_quick_cool.attr,
	&dev_attr_power_limits.attr,
	&dev_attr_battery_health.attr,
	&dev_attr_usb_charging.attr,
	&dev_attr_auto_power_on.attr,
	&dev_attr_gpu_mode.attr,
	&dev_attr_fan_sensitivity.attr,
	&dev_attr_ec_sleep.attr,
	&dev_attr_fan_curve.attr,
	&dev_attr_toggle_numlock.attr,
	NULL
};
ATTRIBUTE_GROUPS(xptera_wmi);

/* ---------------- Main ACPIMethod WMI driver ---------------- */

static int xptera_wmi_probe(struct wmi_device *wdev, const void *context)
{
	struct xptera_wmi_data *data;
	u8 ver[4] = { 0 }, p_hi = 0, p_lo = 0, cmax = 0, gmax = 0;
	u32 ssid = 0;
	int i;

	data = devm_kzalloc(&wdev->dev, sizeof(*data), GFP_KERNEL);
	if (!data)
		return -ENOMEM;

	data->wdev = wdev;
	data->ec_mailbox_dirty = true;
	mutex_init(&data->lock);
	dev_set_drvdata(&wdev->dev, data);

	mutex_lock(&data->lock);
	for (i = 0; i < 4; i++)
		xptera_ec_read_locked(data, (u8)i, &ver[i]);
	snprintf(data->ec_version, sizeof(data->ec_version), "%c%c.%c%c",
		 ver[0] ? ver[0] : '0', ver[1] ? ver[1] : '0',
		 ver[2] ? ver[2] : '0', ver[3] ? ver[3] : '0');
	xptera_ec_read_locked(data, 5, &data->sku_id);
	xptera_ec_read_locked(data, 51, &p_hi);
	xptera_ec_read_locked(data, 50, &p_lo);
	snprintf(data->phase, sizeof(data->phase), "%u.%u", p_hi, p_lo);
	if (xptera_domethod_locked(data, XPTERA_DOMETHOD_GET_SSID, &ssid) == 0)
		data->ssid = (u16)(ssid & 0xffff);
	/* Probe immutable hardware max fan RPM from Performance ROM step 9 (EC[6]/[7] shift with mode) */
	if (xptera_index_write_locked(data, 19, 2) == 0 &&
	    xptera_index_write_locked(data, 20, 9) == 0 &&
	    xptera_index_write_locked(data, 18, 155) == 0) {
		xptera_wait_index_cmd_done_locked(data);
		xptera_index_read_locked(data, 48, &cmax);
		xptera_index_read_locked(data, 49, &gmax);
		xptera_index_write_locked(data, 25, 0);
	}
	if (cmax < 20)
		xptera_ec_read_locked(data, 6, &cmax);
	if (gmax < 20)
		xptera_ec_read_locked(data, 7, &gmax);
	data->cpu_max_rpm = (u16)cmax * 100;
	data->gpu_max_rpm = (u16)gmax * 100;

	/* Ensure firmware hotkey WMI events are enabled */
	xptera_domethod_locked(data, XPTERA_DOMETHOD_EN_MODE_EVT, NULL);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_EN_CAM_EVT, NULL);
	xptera_domethod_locked(data, XPTERA_DOMETHOD_EN_MIC_EVT, NULL);
	mutex_unlock(&data->lock);

	data->hwmon_dev = devm_hwmon_device_register_with_info(&wdev->dev, "xptera", data,
							       &xptera_hwmon_chip_info, NULL);
	if (IS_ERR(data->hwmon_dev)) {
		dev_warn(&wdev->dev, "hwmon registration failed: %ld\n",
			 PTR_ERR(data->hwmon_dev));
		data->hwmon_dev = NULL;
	}

#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 14, 0)
	data->ppdev = devm_platform_profile_register(&wdev->dev, "xptera-wmi", data,
						     &xptera_profile_ops);
	if (IS_ERR(data->ppdev)) {
		dev_warn(&wdev->dev, "platform_profile registration failed: %ld\n",
			 PTR_ERR(data->ppdev));
		data->ppdev = NULL;
	}
#endif

	data->numlock_idev = devm_input_allocate_device(&wdev->dev);
	if (data->numlock_idev) {
		data->numlock_idev->name = "X-Ptera NumLock Key";
		data->numlock_idev->phys = "wmi/xptera-numlock";
		data->numlock_idev->id.bustype = BUS_HOST;
		input_set_capability(data->numlock_idev, EV_KEY, KEY_NUMLOCK);
		if (input_register_device(data->numlock_idev)) {
			dev_warn(&wdev->dev, "numlock input registration failed\n");
			data->numlock_idev = NULL;
		}
	}

	mutex_lock(&xptera_active_lock);
	xptera_active_data = data;
	mutex_unlock(&xptera_active_lock);

	dev_info(&wdev->dev, "YiLong 16X WMI ready (EC %s, SSID 0x%04X, fans %u/%u RPM)\n",
		 data->ec_version, data->ssid, data->cpu_max_rpm, data->gpu_max_rpm);
	return 0;
}

static void xptera_wmi_remove(struct wmi_device *wdev)
{
	struct xptera_wmi_data *data = dev_get_drvdata(&wdev->dev);

	mutex_lock(&xptera_active_lock);
	if (xptera_active_data == data)
		xptera_active_data = NULL;
	mutex_unlock(&xptera_active_lock);
}

static const struct wmi_device_id xptera_wmi_id_table[] = {
	{ XPTERA_WMI_METHOD_GUID, NULL },
	{ }
};

static struct wmi_driver xptera_wmi_driver = {
	.driver = {
		.name = "xptera-wmi",
		.dev_groups = xptera_wmi_groups,
	},
	.id_table = xptera_wmi_id_table,
	.no_singleton = true,
	.probe = xptera_wmi_probe,
	.remove = xptera_wmi_remove,
};

/* ---------------- Firmware Hotkey WMI Event Driver ---------------- */

static void xptera_emit_event(struct xptera_event_data *edev)
{
	switch (edev->kind) {
	case XPTERA_EVT_MODE:
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 14, 0)
		mutex_lock(&xptera_active_lock);
		if (xptera_active_data && xptera_active_data->ppdev)
			platform_profile_notify(xptera_active_data->ppdev);
		mutex_unlock(&xptera_active_lock);
#endif
		break;
	case XPTERA_EVT_CAMERA:
		if (edev->idev) {
			input_report_key(edev->idev, KEY_CAMERA, 1);
			input_sync(edev->idev);
			input_report_key(edev->idev, KEY_CAMERA, 0);
			input_sync(edev->idev);
		}
		break;
	case XPTERA_EVT_MIC:
		if (edev->idev) {
			input_report_key(edev->idev, KEY_MICMUTE, 1);
			input_sync(edev->idev);
			input_report_key(edev->idev, KEY_MICMUTE, 0);
			input_sync(edev->idev);
		}
		break;
	}
}

static int xptera_event_probe(struct wmi_device *wdev, const void *context)
{
	struct xptera_event_data *edev;
	int ret;

	edev = devm_kzalloc(&wdev->dev, sizeof(*edev), GFP_KERNEL);
	if (!edev)
		return -ENOMEM;

	edev->kind = (enum xptera_event_kind)(uintptr_t)context;
	dev_set_drvdata(&wdev->dev, edev);

	if (edev->kind == XPTERA_EVT_CAMERA || edev->kind == XPTERA_EVT_MIC) {
		edev->idev = devm_input_allocate_device(&wdev->dev);
		if (!edev->idev)
			return -ENOMEM;

		edev->idev->name = "YiLong 16X WMI Hotkeys";
		edev->idev->phys = "wmi/input0";
		edev->idev->id.bustype = BUS_HOST;
		input_set_capability(edev->idev, EV_KEY,
				     edev->kind == XPTERA_EVT_CAMERA ? KEY_CAMERA : KEY_MICMUTE);
		ret = input_register_device(edev->idev);
		if (ret)
			return ret;
	}
	return 0;
}

#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 18, 0)
static void xptera_event_notify_new(struct wmi_device *wdev, const struct wmi_buffer *data)
{
	struct xptera_event_data *edev = dev_get_drvdata(&wdev->dev);

	if (edev)
		xptera_emit_event(edev);
}
#else
static void xptera_event_notify(struct wmi_device *wdev, union acpi_object *obj)
{
	struct xptera_event_data *edev = dev_get_drvdata(&wdev->dev);

	if (edev)
		xptera_emit_event(edev);
}
#endif

static const struct wmi_device_id xptera_event_id_table[] = {
	{ XPTERA_WMI_MODE_EVENT_GUID, (const void *)XPTERA_EVT_MODE },
	{ XPTERA_WMI_CAMERA_EVENT_GUID, (const void *)XPTERA_EVT_CAMERA },
	{ XPTERA_WMI_MIC_EVENT_GUID, (const void *)XPTERA_EVT_MIC },
	{ }
};

static struct wmi_driver xptera_event_driver = {
	.driver = {
		.name = "xptera-wmi-events",
	},
	.id_table = xptera_event_id_table,
	.no_notify_data = true,
	.no_singleton = true,
	.probe = xptera_event_probe,
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 18, 0)
	.notify_new = xptera_event_notify_new,
#else
	.notify = xptera_event_notify,
#endif
};

static int __init xptera_wmi_init(void)
{
	int ret;

	ret = wmi_driver_register(&xptera_wmi_driver);
	if (ret)
		return ret;

	ret = wmi_driver_register(&xptera_event_driver);
	if (ret) {
		wmi_driver_unregister(&xptera_wmi_driver);
		return ret;
	}
	return 0;
}

static void __exit xptera_wmi_exit(void)
{
	wmi_driver_unregister(&xptera_event_driver);
	wmi_driver_unregister(&xptera_wmi_driver);
}

module_init(xptera_wmi_init);
module_exit(xptera_wmi_exit);

MODULE_DEVICE_TABLE(wmi, xptera_wmi_id_table);
MODULE_AUTHOR("YiLong 16X Linux Control Center Contributors");
MODULE_DESCRIPTION("Mechrevo YiLong 16X (BYD ACPI WMI / EC) Platform Driver");
MODULE_LICENSE("GPL");
