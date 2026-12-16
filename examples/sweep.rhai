// Steps the voltage of channel 1 and measures it with the multimeter, which is
// connected to the output. Switches channel 2 off. Open it in the application, or
// run it with
//
//     cargo run -- --script examples/sweep.rhai --run > sweep.csv

let supply = instrument("rs-hmp2020");
// Or "peaktech-4390".
let meter = instrument("voltcraft-vc650bt");

// Runs at the end in any case, also after an error or Ctrl+C.
on_stop(|| supply.set("output", false));

while meter.read("function") != "DC voltage" {
    prompt("Turn the multimeter to DC voltage");
}

supply.set("ch1.voltage", 0);
supply.set("ch1.current", 0.1);
supply.set("ch1.selected", true);
supply.set("ch2.selected", false);
supply.set("output", true);

for step in 0..=10 {
    let voltage = step * 0.5;
    supply.set("ch1.voltage", voltage);
    // The supply, the circuit and the automatic range need time to settle.
    sleep(1);
    record(#{
        set: voltage,
        supply: supply.read("ch1.voltage_measured"),
        current: supply.read("ch1.current_measured"),
        meter: meter.read("value"),
    });
}
