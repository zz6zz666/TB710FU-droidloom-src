//! Android names the device after its host.
//!
//! The model comes from the device tree, as the host's own About page shows
//! it. The maker is the model's first word when the device tree's first
//! compatible names the same vendor, as in `oneplus,iceland` for "OnePlus Pad
//! 4"; Android reports it as manufacturer and brand. The device name is the host's pretty hostname, else its hostname;
//! Android's system server copies it into `Settings.Global.DEVICE_NAME`.
//!
//! The chassis decides which Android alarms may wake the host from suspend: all
//! of them on a phone or tablet, only alarm clocks on a computer.
//!
//! A host may declare another identity for the cell in
//! `/etc/droidloom/identity.conf`; see [`apply_config`]. Without that file
//! the host alone decides.

use std::fs;

const DEVICE_TREE_MODEL: &str = "/sys/firmware/devicetree/base/model";
const DEVICE_TREE_COMPATIBLE: &str = "/sys/firmware/devicetree/base/compatible";
const DEVICE_TREE_CHASSIS: &str = "/sys/firmware/devicetree/base/chassis-type";
const DMI_CHASSIS: &str = "/sys/class/dmi/id/chassis_type";
const MACHINE_INFO: &str = "/etc/machine-info";
const HOSTNAME: &str = "/proc/sys/kernel/hostname";
const IDENTITY_CONFIG: &str = "/etc/droidloom/identity.conf";
const PROPERTY_OVERRIDE_PREFIX: &str = "property.";
const DEFAULT_MODEL: &str = "Droidloom";
const DEFAULT_BRAND: &str = "Droidloom";
const DEFAULT_DEVICE: &str = "droidloom";
/// Android's limit for a property value, without the terminating NUL.
const VALUE_BYTES: usize = 91;
const DEVICE_BYTES: usize = 32;
const PRODUCT_PARTITIONS: [&str; 9] = [
    "bootimage",
    "system",
    "system_ext",
    "vendor",
    "odm",
    "product",
    "system_dlkm",
    "vendor_dlkm",
    "odm_dlkm",
];
const MODEL_PROPERTIES: [&str; 2] = ["ro.product.model", "ro.product.product.model"];
const MAKER_PROPERTIES: [&str; 4] = [
    "ro.product.manufacturer",
    "ro.product.product.manufacturer",
    "ro.product.brand",
    "ro.product.product.brand",
];
const DEVICE_PROPERTIES: [&str; 3] = [
    "ro.product.device",
    "ro.product.product.device",
    "ro.build.product",
];
const NAME_PROPERTIES: [&str; 2] = ["ro.product.name", "ro.product.product.name"];
pub(crate) const DEVICE_NAME_PROPERTY: &str = "ro.droidloom.device_name";
const CHASSIS_PROPERTY: &str = "ro.droidloom.chassis";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub model: String,
    pub maker: Option<String>,
    pub device: String,
    pub product: String,
    pub name: Option<String>,
    /// As hostnamectl names it; only `handset` and `tablet` matter.
    pub chassis: Option<String>,
    /// Product properties declared by `/etc/droidloom/identity.conf`.
    pub extra_properties: Vec<(String, String)>,
}

impl Identity {
    pub(crate) fn brand(&self) -> &str {
        self.maker.as_deref().unwrap_or(DEFAULT_BRAND)
    }
}

pub(crate) fn host() -> Identity {
    let read = |path| fs::read_to_string(path).ok();
    let tree_model = read(DEVICE_TREE_MODEL).and_then(|model| value(&model));
    let compatible = read(DEVICE_TREE_COMPATIBLE);
    let maker = tree_model
        .as_deref()
        .zip(compatible.as_deref())
        .and_then(|(model, compatible)| maker(model, compatible));
    let device = compatible
        .as_deref()
        .and_then(device_code)
        .unwrap_or_else(|| DEFAULT_DEVICE.to_owned());
    let product = product_name(&device);
    let model = tree_model.unwrap_or_else(|| DEFAULT_MODEL.to_owned());
    let info = read(MACHINE_INFO);
    let name = info
        .as_deref()
        .and_then(|info| machine_info(info, "PRETTY_HOSTNAME"))
        .or_else(|| read(HOSTNAME).and_then(|name| value(&name)));
    let chassis = info
        .as_deref()
        .and_then(|info| machine_info(info, "CHASSIS"))
        .or_else(|| read(DEVICE_TREE_CHASSIS).and_then(|chassis| value(&chassis)))
        .or_else(|| read(DMI_CHASSIS).and_then(|number| dmi_chassis(&number)));
    let mut identity = Identity {
        model,
        maker,
        device,
        product,
        name,
        chassis,
        extra_properties: Vec::new(),
    };
    if let Ok(config) = fs::read_to_string(IDENTITY_CONFIG) {
        apply_config(&mut identity, &config);
    }
    identity
}

/// Applies `/etc/droidloom/identity.conf`, whose `key=value` lines override the
/// host-derived identity. `model`, `manufacturer` (or `brand`), `device`,
/// `name` (or `product`) and `chassis` replace the matching fields;
/// `property.<key>=<value>` appends a product property that Android loads last,
/// such as `ro.product.board` or `ro.build.characteristics`. Blank lines, `#`
/// comments, unknown keys and values that clean to nothing are ignored.
pub(crate) fn apply_config(identity: &mut Identity, config: &str) {
    let mut named = false;
    for line in config.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if let Some(property) = key.strip_prefix(PROPERTY_OVERRIDE_PREFIX) {
            let Some(property) = property_key(property) else {
                continue;
            };
            if managed_property(property) {
                continue;
            }
            let Some(value) = value(raw) else {
                continue;
            };
            if let Some(existing) = identity
                .extra_properties
                .iter_mut()
                .find(|(name, _)| name == property)
            {
                existing.1 = value;
            } else {
                identity.extra_properties.push((property.to_owned(), value));
            }
            continue;
        }
        let Some(value) = value(raw) else {
            continue;
        };
        match key {
            "model" => identity.model = value,
            "manufacturer" | "brand" => identity.maker = Some(value),
            "device" => {
                if let Some(device) = clean_device(&value) {
                    identity.device = device;
                    if !named {
                        identity.product = product_name(&identity.device);
                    }
                }
            }
            "name" | "product" => {
                identity.product = value;
                named = true;
            }
            "chassis" => identity.chassis = Some(value),
            _ => {}
        }
    }
}

fn managed_property(key: &str) -> bool {
    MODEL_PROPERTIES.contains(&key)
        || MAKER_PROPERTIES.contains(&key)
        || DEVICE_PROPERTIES.contains(&key)
        || NAME_PROPERTIES.contains(&key)
        || key == DEVICE_NAME_PROPERTY
        || key == CHASSIS_PROPERTY
}

fn property_key(raw: &str) -> Option<&str> {
    let key = raw.trim();
    (!key.is_empty()
        && key.len() <= VALUE_BYTES
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    .then_some(key)
}

fn clean_device(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .collect();
    let clean = clean.trim_matches(|c| matches!(c, '_' | '-' | '.'));
    (!clean.is_empty() && clean.len() <= DEVICE_BYTES).then(|| clean.to_owned())
}

/// The SMBIOS chassis types that are phones and tablets. Laptops, convertibles
/// and detachables stay unnamed: they are computers.
fn dmi_chassis(number: &str) -> Option<String> {
    match number.trim() {
        "11" => Some("handset".to_owned()),
        "30" => Some("tablet".to_owned()),
        _ => None,
    }
}

/// The model's first word, when the first compatible's vendor prefix is that
/// word in lower case.
fn maker(model: &str, compatible: &str) -> Option<String> {
    let word = model.split_whitespace().next()?;
    let (vendor, _) = compatible.split('\0').next()?.split_once(',')?;
    (vendor == word.to_lowercase()).then(|| word.to_owned())
}

/// The board codename from the first devicetree compatible (`vendor,board`).
fn device_code(compatible: &str) -> Option<String> {
    let (_, board) = compatible.split('\0').next()?.split_once(',')?;
    clean_device(board)
}

fn product_name(device: &str) -> String {
    if device == DEFAULT_DEVICE {
        DEFAULT_DEVICE.to_owned()
    } else {
        format!("{DEFAULT_DEVICE}_{device}")
    }
}

/// Maps a partition-scoped `ro.product.<partition>.<field>` property key to its
/// host-derived replacement value.
pub(crate) fn partition_property<'a>(key: &str, identity: &'a Identity) -> Option<&'a str> {
    let field = if let Some(rest) = key.strip_prefix("ro.product.") {
        match rest.split_once('.') {
            Some((partition, field)) if PRODUCT_PARTITIONS.contains(&partition) => field,
            None => rest,
            Some(_) => return None,
        }
    } else if key == "ro.build.product" {
        return Some(identity.device.as_str());
    } else {
        return None;
    };
    match field {
        "brand" | "manufacturer" => Some(identity.brand()),
        "model" => Some(identity.model.as_str()),
        "device" => Some(identity.device.as_str()),
        "name" => Some(identity.product.as_str()),
        _ => None,
    }
}

/// Replaces the image's model, brand, device, product name, and device name in
/// product properties, which Android loads last.
pub(crate) fn product_properties(original: &str, identity: &Identity) -> String {
    let mut output = String::with_capacity(original.len() + 256);
    for line in original.lines() {
        if line.split_once('=').is_some_and(|(key, _)| {
            let key = key.trim();
            managed_property(key)
                || identity
                    .extra_properties
                    .iter()
                    .any(|(name, _)| name == key)
        }) {
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    for key in MODEL_PROPERTIES {
        output.push_str(&format!("{key}={}\n", identity.model));
    }
    let brand = identity.brand();
    for key in MAKER_PROPERTIES {
        output.push_str(&format!("{key}={brand}\n"));
    }
    for key in DEVICE_PROPERTIES {
        output.push_str(&format!("{key}={}\n", identity.device));
    }
    for key in NAME_PROPERTIES {
        output.push_str(&format!("{key}={}\n", identity.product));
    }
    for (key, value) in &identity.extra_properties {
        output.push_str(&format!("{key}={value}\n"));
    }
    if let Some(name) = &identity.name {
        output.push_str(&format!("{DEVICE_NAME_PROPERTY}={name}\n"));
    }
    if let Some(chassis) = &identity.chassis {
        output.push_str(&format!("{CHASSIS_PROPERTY}={chassis}\n"));
    }
    output
}

/// A value from machine-info(5), which is environment-file syntax.
fn machine_info(info: &str, name: &str) -> Option<String> {
    let raw = info.lines().find_map(|line| {
        let (key, raw) = line.trim().split_once('=')?;
        (key.trim() == name).then_some(raw.trim())
    })?;
    let unquoted = match raw.as_bytes() {
        [b'"', .., b'"'] if raw.len() >= 2 => {
            let mut text = String::new();
            let mut escaped = false;
            for c in raw[1..raw.len() - 1].chars() {
                if escaped || c != '\\' {
                    text.push(c);
                    escaped = false;
                } else {
                    escaped = true;
                }
            }
            text
        }
        [b'\'', .., b'\''] if raw.len() >= 2 => raw[1..raw.len() - 1].to_owned(),
        _ => raw.to_owned(),
    };
    value(&unquoted)
}

/// One property line: no control characters, at most Android's length.
fn value(text: &str) -> Option<String> {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut clean = clean.trim();
    while clean.len() > VALUE_BYTES {
        let mut end = VALUE_BYTES;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        clean = clean[..end].trim_end();
    }
    (!clean.is_empty()).then(|| clean.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_tree_model_is_cleaned() {
        assert_eq!(value("OnePlus 12R\0").as_deref(), Some("OnePlus 12R"));
        assert_eq!(value("\0\n"), None);
        let long = "é".repeat(60);
        assert!(value(&long).unwrap().len() <= VALUE_BYTES);
    }

    #[test]
    fn machine_info_reads_quoted_and_plain_values() {
        let info = "CHASSIS=handset\nPRETTY_HOSTNAME=\"Kai's \\\"phone\\\"\"\n";
        assert_eq!(machine_info(info, "PRETTY_HOSTNAME").as_deref(), Some("Kai's \"phone\""));
        assert_eq!(
            machine_info("PRETTY_HOSTNAME=Aston", "PRETTY_HOSTNAME").as_deref(),
            Some("Aston")
        );
        assert_eq!(machine_info("PRETTY_HOSTNAME=''", "PRETTY_HOSTNAME"), None);
        assert_eq!(machine_info("CHASSIS=handset", "PRETTY_HOSTNAME"), None);
        assert_eq!(machine_info(info, "CHASSIS").as_deref(), Some("handset"));
    }

    #[test]
    fn only_dmi_phones_and_tablets_are_named() {
        assert_eq!(dmi_chassis("11\n").as_deref(), Some("handset"));
        assert_eq!(dmi_chassis("30\n").as_deref(), Some("tablet"));
        for computer in ["3", "9", "10", "31", "32"] {
            assert_eq!(dmi_chassis(computer), None);
        }
    }

    #[test]
    fn replaces_the_image_identity_and_keeps_everything_else() {
        let identity = Identity {
            model: "OnePlus 12R".into(),
            maker: Some("OnePlus".into()),
            device: "aston".into(),
            product: "droidloom_aston".into(),
            name: Some("AstonDenial".into()),
            chassis: Some("handset".into()),
            extra_properties: Vec::new(),
        };
        let input = "# image\nro.product.product.model=Cuttlefish arm64 phone\nro.product.product.brand=generic\nro.product.product.device=vsoc_arm64_only\nro.product.product.name=aosp_cf\n";
        let result = product_properties(input, &identity);
        assert_eq!(
            result,
            "# image\nro.product.model=OnePlus 12R\nro.product.product.model=OnePlus 12R\nro.product.manufacturer=OnePlus\nro.product.product.manufacturer=OnePlus\nro.product.brand=OnePlus\nro.product.product.brand=OnePlus\nro.product.device=aston\nro.product.product.device=aston\nro.build.product=aston\nro.product.name=droidloom_aston\nro.product.product.name=droidloom_aston\nro.droidloom.device_name=AstonDenial\nro.droidloom.chassis=handset\n"
        );
        assert_eq!(product_properties(&result, &identity), result);
        let unnamed = Identity {
            model: DEFAULT_MODEL.into(),
            maker: None,
            device: DEFAULT_DEVICE.into(),
            product: DEFAULT_DEVICE.into(),
            name: None,
            chassis: None,
            extra_properties: Vec::new(),
        };
        let result = product_properties(input, &unnamed);
        assert!(!result.contains(DEVICE_NAME_PROPERTY));
        assert!(result.contains("ro.product.product.brand=Droidloom\n"));
        assert!(result.contains("ro.product.product.device=droidloom\n"));
        assert!(result.contains("ro.product.product.name=droidloom\n"));
    }

    #[test]
    fn maker_and_device_code_come_from_first_compatible() {
        let compatible = "oneplus,iceland\0qcom,kaanapali\0";
        assert_eq!(maker("OnePlus Pad 4", compatible).as_deref(), Some("OnePlus"));
        assert_eq!(device_code(compatible).as_deref(), Some("iceland"));
        assert_eq!(product_name("iceland"), "droidloom_iceland");
        assert_eq!(product_name("droidloom"), "droidloom");
        assert_eq!(maker("Pad 4", compatible), None);
        assert_eq!(maker("OnePlus Pad 4", "qcom,kaanapali\0"), None);
        assert_eq!(maker("OnePlus Pad 4", "oneplus\0"), None);
        assert_eq!(device_code("oneplus\0"), None);
    }

    #[test]
    fn config_overrides_identity_and_appends_product_properties() {
        let mut identity = Identity {
            model: "Lenovo TB710FU".into(),
            maker: Some("Lenovo".into()),
            device: "tb710fu".into(),
            product: "droidloom_tb710fu".into(),
            name: Some("zz6zz666".into()),
            chassis: Some("tablet".into()),
            extra_properties: Vec::new(),
        };
        let config = "# Xiaomi Pad 8 Pro\n\
            model = 25091RP04C\n\
            manufacturer = Xiaomi\n\
            device = piano\n\
            name = piano\n\
            chassis = tablet\n\
            property.ro.product.board = sun\n\
            property.ro.product.marketname = Xiaomi Pad 8 Pro\n\
            property.ro.build.characteristics = tablet\n\
            property.ro.product.model = ignored\n";
        apply_config(&mut identity, config);
        assert_eq!(identity.model, "25091RP04C");
        assert_eq!(identity.brand(), "Xiaomi");
        assert_eq!(identity.device, "piano");
        assert_eq!(identity.product, "piano");
        assert_eq!(identity.chassis.as_deref(), Some("tablet"));
        assert_eq!(identity.name.as_deref(), Some("zz6zz666"));
        assert_eq!(
            identity.extra_properties,
            vec![
                ("ro.product.board".to_owned(), "sun".to_owned()),
                (
                    "ro.product.marketname".to_owned(),
                    "Xiaomi Pad 8 Pro".to_owned()
                ),
                (
                    "ro.build.characteristics".to_owned(),
                    "tablet".to_owned()
                ),
            ]
        );
        let input = "ro.product.model=Lenovo TB710FU\n\
            ro.product.product.model=Lenovo TB710FU\n\
            ro.product.manufacturer=Lenovo\n\
            ro.product.product.manufacturer=Lenovo\n\
            ro.product.brand=Lenovo\n\
            ro.product.product.brand=Lenovo\n\
            ro.product.device=tb710fu\n\
            ro.product.product.device=tb710fu\n\
            ro.build.product=tb710fu\n\
            ro.product.name=droidloom_tb710fu\n\
            ro.product.product.name=droidloom_tb710fu\n\
            ro.product.board=pineapple\n\
            ro.build.characteristics=default\n\
            ro.build.id=CP2A.260605.016\n";
        let result = product_properties(input, &identity);
        assert_eq!(
            result,
            "ro.build.id=CP2A.260605.016\n\
             ro.product.model=25091RP04C\n\
             ro.product.product.model=25091RP04C\n\
             ro.product.manufacturer=Xiaomi\n\
             ro.product.product.manufacturer=Xiaomi\n\
             ro.product.brand=Xiaomi\n\
             ro.product.product.brand=Xiaomi\n\
             ro.product.device=piano\n\
             ro.product.product.device=piano\n\
             ro.build.product=piano\n\
             ro.product.name=piano\n\
             ro.product.product.name=piano\n\
             ro.product.board=sun\n\
             ro.product.marketname=Xiaomi Pad 8 Pro\n\
             ro.build.characteristics=tablet\n\
             ro.droidloom.device_name=zz6zz666\n\
             ro.droidloom.chassis=tablet\n"
        );
        assert_eq!(product_properties(&result, &identity), result);
    }

    #[test]
    fn config_device_alone_follows_the_droidloom_product_name() {
        let mut identity = Identity {
            model: "OnePlus Pad 4".into(),
            maker: Some("OnePlus".into()),
            device: "iceland".into(),
            product: "droidloom_iceland".into(),
            name: None,
            chassis: None,
            extra_properties: Vec::new(),
        };
        let config = "brand=Aster\n\
            \n\
            device=nx809j\n\
            unknown=value\n\
            property=bad\n\
            property.bad key=value\n\
            property.ro.product.device=ignored\n\
            property.ro.product.board=\n";
        apply_config(&mut identity, config);
        assert_eq!(identity.brand(), "Aster");
        assert_eq!(identity.device, "nx809j");
        assert_eq!(identity.product, "droidloom_nx809j");
        assert!(identity.extra_properties.is_empty());
        apply_config(
            &mut identity,
            "device=other\n\
             name=custom\n\
             property.ro.product.board=a\n\
             property.ro.product.board=b\n",
        );
        assert_eq!(identity.device, "other");
        assert_eq!(identity.product, "custom");
        assert_eq!(
            identity.extra_properties,
            vec![("ro.product.board".to_owned(), "b".to_owned())]
        );
    }

    #[test]
    fn tracked_xiaomi_pad_8_pro_config_matches_the_recorded_identity() {
        let mut identity = Identity {
            model: "Lenovo TB710FU".into(),
            maker: None,
            device: "tb710fu".into(),
            product: "droidloom_tb710fu".into(),
            name: Some("zz6zz666".into()),
            chassis: Some("tablet".into()),
            extra_properties: Vec::new(),
        };
        apply_config(
            &mut identity,
            include_str!("../../../tb710fu/identity/xiaomi-pad-8-pro.conf"),
        );
        assert_eq!(identity.model, "25091RP04C");
        assert_eq!(identity.brand(), "Xiaomi");
        assert_eq!(identity.device, "piano");
        assert_eq!(identity.product, "piano");
        let properties = product_properties("", &identity);
        for line in [
            "ro.product.model=25091RP04C",
            "ro.product.product.model=25091RP04C",
            "ro.product.manufacturer=Xiaomi",
            "ro.product.product.manufacturer=Xiaomi",
            "ro.product.brand=Xiaomi",
            "ro.product.product.brand=Xiaomi",
            "ro.product.device=piano",
            "ro.product.product.device=piano",
            "ro.build.product=piano",
            "ro.product.name=piano",
            "ro.product.product.name=piano",
            "ro.product.board=sun",
            "ro.product.marketname=Xiaomi Pad 8 Pro",
            "ro.build.characteristics=tablet",
            "ro.droidloom.chassis=tablet",
        ] {
            assert!(properties.contains(&format!("{line}\n")), "{line}");
        }
    }
}
