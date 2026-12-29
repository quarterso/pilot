//! The vibration spectrum of an ArduPilot log with batch samples: a log is written at run time with a known sine in the
//! gyro, and its peak is found at that frequency.

use pilot::dataflash::write::{fmt, message};
use pilot::spectrum::{sources, spectrum, too_slow};

#[test]
fn batch_samples_are_read_and_their_sine_is_found() {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 20, 3 + 8 + 2 + 1 + 1 + 2 + 2 + 8 + 4, "ISBH", "QHBBHHQf", "TimeUS,N,type,instance,mul,smp_cnt,SampleUS,smp_rate");
    fmt(&mut v, 21, 3 + 8 + 2 + 2 + 64 * 3, "ISBD", "QHHaaa", "TimeUS,N,seqno,x,y,z");
    let (rate, mul, f) = (2000f32, 1000u16, 180.0f64);
    for n in 0..4u16 {
        let first = 5_000_000u64 + u64::from(n) * 1_000_000;
        let mut h = first.to_le_bytes().to_vec();
        h.extend(n.to_le_bytes());
        h.extend([1u8, 0]);
        h.extend(mul.to_le_bytes());
        h.extend(1024u16.to_le_bytes());
        h.extend(first.to_le_bytes());
        h.extend(rate.to_le_bytes());
        message(&mut v, 20, &h);
        for seq in 0..32u16 {
            let mut d = (first + u64::from(seq)).to_le_bytes().to_vec();
            d.extend(n.to_le_bytes());
            d.extend(seq.to_le_bytes());
            for axis in 0..3 {
                for j in 0..32u32 {
                    let t = (f64::from(seq) * 32. + f64::from(j)) / f64::from(rate);
                    let x = if axis == 0 { 0.5 * (2. * std::f64::consts::PI * f * t).sin() } else { 0.01 };
                    d.extend(((x * f64::from(mul)) as i16).to_le_bytes());
                }
            }
            message(&mut v, 21, &d);
        }
    }
    let log = pilot::dataflash::read(&v).unwrap();
    let gx = &log.signals["ISBD.GyrX"];
    assert_eq!(gx.v.len(), 4 * 32 * 32);
    assert_eq!(sources(&log)[0].0, "ISBD.GyrX");
    assert_eq!(too_slow(&log), None, "2 kHz reaches the motors");
    let s = spectrum(gx, 0., 100.).unwrap();
    let (peak, amp) = s.peak(20.).unwrap();
    assert!((peak - f).abs() <= s.rate / 1024., "{peak}");
    assert!((amp - 0.5).abs() < 0.1, "{amp}");
}
