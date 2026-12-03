use crate::{shizuku::activity_call, MINECRAFT};
use android_activity::AndroidApp;
use eframe::egui;
use jni::objects::{JByteArray, JObjectArray, JString};

pub struct GameInfo {
    pub name: String,
    pub icon: Option<egui::TextureHandle>,
}

pub fn game(app: &AndroidApp, ctx: &egui::Context, package: &str) -> GameInfo {
    let found = activity_call(app, |env, activity| {
        let package = env.new_string(package)?;
        let value = env
            .call_method(
                activity,
                "gameInfo",
                "(Ljava/lang/String;)[Ljava/lang/Object;",
                &[(&package).into()],
            )?
            .l()?;
        if value.is_null() {
            return Ok(None);
        }
        let array = JObjectArray::from(value);
        let name = JString::from(env.get_object_array_element(&array, 0)?);
        let name = String::from(env.get_string(&name)?);
        let data = JByteArray::from(env.get_object_array_element(&array, 1)?);
        Ok(Some((name, env.convert_byte_array(data)?)))
    })
    .ok()
    .flatten();
    match found {
        Some((name, data)) => {
            let icon = image::load_from_memory_with_format(&data, image::ImageFormat::Png)
                .ok()
                .map(|bitmap| {
                    let image = bitmap.into_rgba8();
                    let size = [image.width() as usize, image.height() as usize];
                    ctx.load_texture(
                        package,
                        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                        Default::default(),
                    )
                });
            GameInfo { name, icon }
        }
        None => GameInfo {
            name: if package == MINECRAFT {
                "Minecraft".into()
            } else {
                package.into()
            },
            icon: None,
        },
    }
}

pub fn vitals(app: &AndroidApp) -> [String; 4] {
    activity_call(app, |env, activity| {
        let data = JObjectArray::from(
            env.call_method(activity, "deviceVitals", "()[Ljava/lang/String;", &[])?
                .l()?,
        );
        let mut values = [const { String::new() }; 4];
        for (index, value) in values.iter_mut().enumerate() {
            let entry = JString::from(env.get_object_array_element(&data, index as i32)?);
            *value = String::from(env.get_string(&entry)?);
        }
        Ok(values)
    })
    .unwrap_or_default()
}

pub fn maximum_refresh(app: &AndroidApp) -> Option<u32> {
    let rate = activity_call(app, |env, activity| {
        env.call_method(activity, "maximumRefreshCentihz", "()I", &[])?
            .i()
    })
    .ok()?;
    (3000..=54000).contains(&rate).then_some(rate as u32)
}

pub fn screen_density(app: &AndroidApp) -> Option<u32> {
    let value = activity_call(app, |env, activity| {
        env.call_method(activity, "screenDensityDpi", "()I", &[])?
            .i()
    })
    .ok()?;
    (72..=960).contains(&value).then_some(value as u32)
}
