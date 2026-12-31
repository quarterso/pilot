//! The ready curves that tuning and flight review ask for beyond the first ones: rates against their setpoints, position,
//! outputs, sticks, the terms of the rate controller, the estimator, sensors and load. A view is offered only for the
//! signals that the log has.

use crate::flight::View;
use crate::log::FlightLog;

type Curve = (&'static str, &'static str, &'static str);

/// Name of the view and its curves: signal as the log names it, the name to show, and its unit. PX4, ArduPilot and a table
/// of a Betaflight blackbox.
const VIEWS: &[(&str, &[Curve])] = &[
    ("Yaw angle", &[("ATT.Yaw", "yaw", "°"), ("ATT.DesYaw", "setpoint", "°")]),
    ("Roll rate", &[("vehicle_rates_setpoint.roll", "setpoint", "rad/s"), ("vehicle_angular_velocity.xyz[0]", "rate", "rad/s"), ("RATE.RDes", "setpoint", "°/s"), ("RATE.R", "rate", "°/s"), ("setpoint[0]", "setpoint", "°/s"), ("gyroADC[0]", "gyro", "°/s"), ("gyroUnfilt[0]", "gyro unfiltered", "°/s")]),
    ("Pitch rate", &[("vehicle_rates_setpoint.pitch", "setpoint", "rad/s"), ("vehicle_angular_velocity.xyz[1]", "rate", "rad/s"), ("RATE.PDes", "setpoint", "°/s"), ("RATE.P", "rate", "°/s"), ("setpoint[1]", "setpoint", "°/s"), ("gyroADC[1]", "gyro", "°/s"), ("gyroUnfilt[1]", "gyro unfiltered", "°/s")]),
    ("Yaw rate", &[("vehicle_rates_setpoint.yaw", "setpoint", "rad/s"), ("vehicle_angular_velocity.xyz[2]", "rate", "rad/s"), ("RATE.YDes", "setpoint", "°/s"), ("RATE.Y", "rate", "°/s"), ("setpoint[2]", "setpoint", "°/s"), ("gyroADC[2]", "gyro", "°/s"), ("gyroUnfilt[2]", "gyro unfiltered", "°/s")]),
    ("Position", &[("vehicle_local_position.x", "north", "m"), ("vehicle_local_position_setpoint.x", "north setpoint", "m"), ("vehicle_local_position.y", "east", "m"), ("vehicle_local_position_setpoint.y", "east setpoint", "m"), ("PSCN.PN", "north", "m"), ("PSCN.TPN", "north setpoint", "m"), ("PSCE.PE", "east", "m"), ("PSCE.TPE", "east setpoint", "m")]),
    ("Outputs", &[("actuator_outputs.output[0]", "output 1", "µs"), ("actuator_outputs.output[1]", "output 2", "µs"), ("actuator_outputs.output[2]", "output 3", "µs"), ("actuator_outputs.output[3]", "output 4", "µs"), ("actuator_outputs.output[4]", "output 5", "µs"), ("actuator_outputs.output[5]", "output 6", "µs"), ("actuator_outputs.output[6]", "output 7", "µs"), ("actuator_outputs.output[7]", "output 8", "µs")]),
    ("Sticks", &[("manual_control_setpoint.roll", "roll", ""), ("manual_control_setpoint.pitch", "pitch", ""), ("manual_control_setpoint.yaw", "yaw", ""), ("manual_control_setpoint.throttle", "throttle", ""), ("manual_control_setpoint.y", "roll", ""), ("manual_control_setpoint.x", "pitch", ""), ("manual_control_setpoint.r", "yaw", ""), ("manual_control_setpoint.z", "throttle", ""), ("RCIN.C1", "channel 1", "µs"), ("RCIN.C2", "channel 2", "µs"), ("RCIN.C3", "channel 3", "µs"), ("RCIN.C4", "channel 4", "µs"), ("rcCommand[0]", "roll", ""), ("rcCommand[1]", "pitch", ""), ("rcCommand[2]", "yaw", ""), ("rcCommand[3]", "throttle", "")]),
    ("Roll terms", &[("PIDR.P", "P", ""), ("PIDR.I", "I", ""), ("PIDR.D", "D", ""), ("PIDR.FF", "feed forward", ""), ("axisP[0]", "P", ""), ("axisI[0]", "I", ""), ("axisD[0]", "D", ""), ("axisF[0]", "feed forward", ""), ("rate_ctrl_status.rollspeed_integ", "I", "")]),
    ("Pitch terms", &[("PIDP.P", "P", ""), ("PIDP.I", "I", ""), ("PIDP.D", "D", ""), ("PIDP.FF", "feed forward", ""), ("axisP[1]", "P", ""), ("axisI[1]", "I", ""), ("axisD[1]", "D", ""), ("axisF[1]", "feed forward", ""), ("rate_ctrl_status.pitchspeed_integ", "I", "")]),
    ("Yaw terms", &[("PIDY.P", "P", ""), ("PIDY.I", "I", ""), ("PIDY.D", "D", ""), ("PIDY.FF", "feed forward", ""), ("axisP[2]", "P", ""), ("axisI[2]", "I", ""), ("axisF[2]", "feed forward", ""), ("rate_ctrl_status.yawspeed_integ", "I", "")]),
    ("Power use", &[("battery_status.discharged_mah", "used", "mAh"), ("BAT.CurrTot", "used", "mAh"), ("POWR.Vcc", "board supply", "V"), ("system_power.voltage5v_v", "board supply", "V"), ("vbatLatest (V)", "battery", "V"), ("amperageLatest (A)", "current", "A")]),
    ("Magnetometer", &[("vehicle_magnetometer.magnetometer_ga[0]", "x", "gauss"), ("vehicle_magnetometer.magnetometer_ga[1]", "y", "gauss"), ("vehicle_magnetometer.magnetometer_ga[2]", "z", "gauss"), ("MAG.MagX", "x", ""), ("MAG.MagY", "y", ""), ("MAG.MagZ", "z", "")]),
    ("Airspeed", &[("airspeed_validated.calibrated_airspeed_m_s", "calibrated", "m/s"), ("airspeed.indicated_airspeed_m_s", "indicated", "m/s"), ("ARSP.Airspeed", "airspeed", "m/s")]),
    ("Estimator", &[("estimator_status.mag_test_ratio", "magnetometer", ""), ("estimator_status.vel_test_ratio", "speed", ""), ("estimator_status.pos_test_ratio", "position", ""), ("estimator_status.hgt_test_ratio", "height", ""), ("XKF4.SV", "speed", ""), ("XKF4.SP", "position", ""), ("XKF4.SH", "height", ""), ("XKF4.SM", "magnetometer", ""), ("NKF4.SV", "speed", ""), ("NKF4.SP", "position", ""), ("NKF4.SH", "height", ""), ("NKF4.SM", "magnetometer", "")]),
    ("Computer load", &[("cpuload.load", "processor", ""), ("cpuload.ram_usage", "memory", ""), ("PM.Load", "processor, per thousand", ""), ("PM.NLon", "long loops", "")]),
    ("Temperature", &[("sensor_accel.temperature", "accelerometer", "°C"), ("sensor_gyro.temperature", "gyro", "°C"), ("sensor_baro.temperature", "barometer", "°C"), ("vehicle_air_data.baro_temp_celcius", "air data", "°C"), ("IMU.T", "IMU", "°C"), ("BARO.Temp", "barometer", "°C"), ("esc_status.esc[0].esc_temperature", "ESC 1", "°C")]),
    ("Radio", &[("input_rc.rssi", "signal strength", ""), ("RSSI.RXRSSI", "signal strength", ""), ("rssi", "signal strength", "")]),
    ("Motor speed", &[("esc_status.esc[0].esc_rpm", "motor 1", "rpm"), ("esc_status.esc[1].esc_rpm", "motor 2", "rpm"), ("esc_status.esc[2].esc_rpm", "motor 3", "rpm"), ("esc_status.esc[3].esc_rpm", "motor 4", "rpm"), ("eRPM[0]", "motor 1", ""), ("eRPM[1]", "motor 2", ""), ("eRPM[2]", "motor 3", ""), ("eRPM[3]", "motor 4", "")]),
];

/// Whether a view is one of these.
pub fn is_extra(name: &str) -> bool {
    VIEWS.iter().any(|v| v.0 == name)
}

/// Adds the views that this log has something for.
pub fn add(log: &FlightLog, out: &mut Vec<View>) {
    for (name, list) in VIEWS {
        let curves: Vec<_> = list.iter().filter(|(s, ..)| log.signals.get(*s).is_some_and(|s| s.v.len() > 1)).map(|(s, n, u)| (s.to_string(), n.to_string(), *u)).collect();
        if !curves.is_empty() {
            out.push(View { name: *name, curves });
        }
    }
}
