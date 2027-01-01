use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::shop_pools::TypedShopPools;
use oakentower_model::{
    ActivationPriority, DamageType, ItemDef, ItemStats, PassEffect, PassStat, ProjectileDescriptor,
    SpriteBBox,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Typed catalog of items parsed from `data/items/*/data.json`,
/// with optional metadata overlay.
#[derive(Debug, Clone, Default)]
pub struct TypedItemCatalog {
    items: Vec<(String, ItemDef)>,
    index: HashMap<String, usize>,
    shop_pools: Option<TypedShopPools>,
}

impl TypedItemCatalog {
    fn from_map(map: BTreeMap<String, ItemDef>, shop_pools: Option<TypedShopPools>) -> Self {
        let mut items = Vec::with_capacity(map.len());
        let mut index = HashMap::with_capacity(map.len());
        for (slug, def) in map {
            let pos = items.len();
            index.insert(slug.clone(), pos);
            items.push((slug, def));
        }
        Self {
            items,
            index,
            shop_pools,
        }
    }

    /// Parse all item definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let raw_items = catalog
            .collection("items")
            .ok_or_else(|| CatalogError::missing_collection("items"))?;
        let mut items = BTreeMap::new();
        for (slug, value) in raw_items {
            let def = parse_item_def(slug, value)
                .map_err(|msg| CatalogError::invalid_record(format!("item '{slug}'"), msg))?;
            items.insert(slug.clone(), def);
        }
        let shop_pools = catalog
            .collection("shop-pools")
            .map(|_| TypedShopPools::from_catalog(catalog))
            .transpose()?;
        Ok(Self::from_map(items, shop_pools))
    }

    /// Parse item records held in memory, for hosts without file access such as WASM.
    pub fn from_records<'a>(
        records: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, CatalogError> {
        let mut items = BTreeMap::new();
        for json in records {
            let value: Value =
                serde_json::from_str(json).map_err(|e| CatalogError::json("item record", e))?;
            let slug = value["id"].as_str().unwrap_or("<missing id>").to_owned();
            let def = parse_item_def(&slug, &value)
                .map_err(|msg| CatalogError::invalid_record(format!("item '{slug}'"), msg))?;
            items.insert(slug, def);
        }
        Ok(Self::from_map(items, None))
    }

    /// Load `Catalog` from the default data directory and build a [`TypedItemCatalog`].
    pub fn load_default() -> Result<Self, CatalogError> {
        let catalog = Catalog::load_default()?;
        Self::from_catalog(&catalog)
    }

    /// Overlay optional item metadata (`activation_priority`,
    /// `has_start_of_combat`, `projectile` bbox/speed) from a JSON file.
    pub fn load_item_metadata_json(&mut self, path: &Path) -> Result<(), CatalogError> {
        let raw = std::fs::read_to_string(path).map_err(|e| CatalogError::io(path, e))?;
        self.load_item_metadata_str(&raw)
    }

    /// Overlay optional item metadata from a JSON string.
    ///
    /// Accepts either a top-level map `{ "<slug>": { ... } }` or a wrapped
    /// `{ "items": { "<slug>": { ... } } }` object.
    pub fn load_item_metadata_str(&mut self, json: &str) -> Result<(), CatalogError> {
        let root: Value =
            serde_json::from_str(json).map_err(|e| CatalogError::json("metadata overlay", e))?;
        let obj = root.as_object().ok_or_else(|| {
            CatalogError::invalid_record(
                "metadata overlay",
                "metadata overlay root must be a JSON object",
            )
        })?;
        let entries = obj.get("items").and_then(Value::as_object).unwrap_or(obj);

        for (slug, meta) in entries {
            let Some(&idx) = self.index.get(slug) else {
                continue;
            };
            let def = &mut self.items[idx].1;
            let meta_obj = meta.as_object().ok_or_else(|| {
                CatalogError::invalid_record(
                    format!("metadata for '{slug}'"),
                    "must be a JSON object",
                )
            })?;

            if let Some(id) = meta_obj.get("activation_priority").and_then(Value::as_u64) {
                let id_u32 = u32::try_from(id).map_err(|_| {
                    CatalogError::invalid_record(
                        format!("metadata for '{slug}'"),
                        "activation_priority out of u32 range",
                    )
                })?;
                def.activation_priority = Some(ActivationPriority::new(id_u32));
            }
            if let Some(soc) = meta_obj.get("has_start_of_combat").and_then(Value::as_bool) {
                def.has_start_of_combat = soc;
            }
            if let Some(proj_val) = meta_obj.get("projectile") {
                if proj_val.is_null() {
                    def.projectile = None;
                } else {
                    def.projectile =
                        Some(parse_projectile_descriptor(proj_val).map_err(|msg| {
                            CatalogError::invalid_record(
                                format!("projectile metadata for '{slug}'"),
                                msg,
                            )
                        })?);
                }
            }
        }

        Ok(())
    }

    /// Shop pools of the same catalog. Records held in memory have none.
    pub fn shop_pools(&self) -> Option<&TypedShopPools> {
        self.shop_pools.as_ref()
    }

    pub fn get(&self, id: &str) -> Option<&ItemDef> {
        self.index.get(id).map(|&idx| &self.items[idx].1)
    }

    /// Return the activation priority for `id` (from metadata overlay).
    pub fn activation_priority(&self, id: &str) -> Option<ActivationPriority> {
        self.get(id).and_then(|def| def.activation_priority)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &ItemDef)> {
        self.items.iter().map(|(k, v)| (k.as_str(), v))
    }
}

fn parse_item_def(_slug: &str, value: &Value) -> Result<ItemDef, String> {
    let id = value["id"]
        .as_str()
        .ok_or("missing string field 'id'")?
        .to_owned();
    let display_name = value["display_name"].as_str().unwrap_or(&id).to_owned();

    let damage_type = match value.get("damage_type") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => match s.as_str() {
            "Melee" => Some(DamageType::Melee),
            "Ranged" => Some(DamageType::Ranged),
            other => return Err(format!("unknown damage_type '{other}'")),
        },
        Some(_) => return Err("damage_type must be a string or null".to_owned()),
    };

    let tags = parse_string_list(value, "tags")?;
    let packs = parse_string_list(value, "packs")?;

    let intrinsic_lifesteal = value
        .get("intrinsic_lifesteal")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let stars_obj = value
        .get("star_stats")
        .and_then(Value::as_object)
        .ok_or("missing object field 'star_stats'")?;

    let mut star_stats = [
        parse_star_stats(stars_obj, "0")?,
        parse_star_stats(stars_obj, "1")?,
        parse_star_stats(stars_obj, "2")?,
        parse_star_stats(stars_obj, "3")?,
    ];
    if intrinsic_lifesteal {
        for stats in &mut star_stats {
            stats.lifesteal = 1.0;
        }
    }

    let abilities = ["0", "1", "2", "3"].map(|star| {
        value
            .get("abilities")
            .and_then(|a| a.get(star))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    });

    Ok(ItemDef {
        id,
        display_name,
        activation_priority: None,
        damage_type,
        tags,
        packs,
        rarity: value["rarity"].as_str().unwrap_or_default().to_owned(),
        intrinsic_lifesteal,
        has_start_of_combat: false,
        projectile: None,
        star_stats,
        abilities,
        pass_effect: value
            .get("pass_effect")
            .map(parse_pass_effect)
            .transpose()?,
    })
}

fn parse_pass_effect(value: &Value) -> Result<PassEffect, String> {
    let stat = match value["stat"].as_str() {
        Some("cheap_rerolls") => PassStat::CheapRerolls,
        Some("item_damage") => PassStat::ItemDamage,
        Some("max_hp") => PassStat::MaxHp,
        Some("gold") => PassStat::Gold,
        Some("xp") => PassStat::Xp,
        _ => return Err("pass_effect has an unknown stat".to_owned()),
    };
    let number = |field: &str| {
        let number = value[field].as_u64().and_then(|n| u32::try_from(n).ok());
        number.ok_or_else(|| format!("pass_effect needs a whole number for '{field}'"))
    };
    Ok(PassEffect {
        stat,
        base: number("base")?,
        per_potency: number("per_potency")?,
    })
}

fn parse_string_list(value: &Value, field: &str) -> Result<Vec<String>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(entries)) => entries
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| format!("{field} entry must be a string"))
            })
            .collect(),
        Some(_) => Err(format!("{field} must be an array of strings")),
    }
}

fn parse_star_stats(
    stars: &serde_json::Map<String, Value>,
    star_key: &str,
) -> Result<ItemStats, String> {
    let map = stars
        .get(star_key)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("missing star_stats['{star_key}']"))?;

    let stat = |name: &str| -> f64 { map.get(name).and_then(Value::as_f64).unwrap_or(0.0) };

    Ok(ItemStats {
        cooldown: stat("cooldown"),
        damage: stat("damage"),
        crit: stat("crit"),
        shield: stat("shield"),
        heal: stat("heal"),
        bleed: stat("bleed"),
        burn: stat("burn"),
        poison: stat("poison"),
        shock: stat("shock"),
        multicast: stat("multicast"),
        lifesteal: stat("lifesteal"),
        cost: stat("cost"),
        charges: map.get("charges").and_then(Value::as_f64),
    })
}

fn parse_projectile_descriptor(value: &Value) -> Result<ProjectileDescriptor, String> {
    let obj = value
        .as_object()
        .ok_or("projectile descriptor must be a JSON object")?;
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("missing projectile.kind")?
        .to_owned();
    let base_speed = obj
        .get("base_speed")
        .and_then(Value::as_f64)
        .ok_or("missing projectile.base_speed")?;
    let scale = obj.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    let quadratic_tick_scale = obj
        .get("quadratic_tick_scale")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let collision_radius = obj
        .get("collision_radius")
        .and_then(Value::as_f64)
        .ok_or("missing projectile.collision_radius")?;
    let bbox = parse_sprite_bbox(obj.get("bbox").ok_or("missing projectile.bbox")?)?;

    Ok(ProjectileDescriptor {
        kind,
        base_speed,
        scale,
        quadratic_tick_scale,
        collision_radius,
        bbox,
    })
}

fn parse_sprite_bbox(value: &Value) -> Result<SpriteBBox, String> {
    let obj = value.as_object().ok_or("bbox must be a JSON object")?;
    let get_u32 = |k: &str| -> Result<u32, String> {
        let v = obj
            .get(k)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("missing bbox.{k}"))?;
        u32::try_from(v).map_err(|_| format!("bbox.{k} out of u32 range"))
    };
    let get_i32 = |k: &str| -> Result<i32, String> {
        let v = obj
            .get(k)
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("missing bbox.{k}"))?;
        i32::try_from(v).map_err(|_| format!("bbox.{k} out of i32 range"))
    };

    Ok(SpriteBBox {
        width: get_u32("width")?,
        height: get_u32("height")?,
        left: get_i32("left")?,
        top: get_i32("top")?,
        right: get_i32("right")?,
        bottom: get_i32("bottom")?,
        origin_x: get_i32("origin_x")?,
        origin_y: get_i32("origin_y")?,
    })
}
