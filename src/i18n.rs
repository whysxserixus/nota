use std::sync::atomic::{AtomicUsize, Ordering};

pub const LANGS: [&str; 3] = ["uk", "en", "ru"];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn current() -> &'static str {
    LANGS[CURRENT.load(Ordering::Relaxed)]
}

pub fn valid(selected: &str) -> bool {
    selected.is_empty() || LANGS.contains(&selected)
}

pub fn effective(selected: &str) -> &'static str {
    match LANGS.iter().find(|l| **l == selected) {
        Some(code) => code,
        None => system(),
    }
}

pub fn set(selected: &str) -> &'static str {
    let code = effective(selected);
    CURRENT.store(LANGS.iter().position(|l| *l == code).unwrap_or(0), Ordering::Relaxed);
    code
}

#[cfg(windows)]
fn system() -> &'static str {
    let primary = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff;
    match primary {
        0x22 => "uk",
        0x19 => "ru",
        _ => "en",
    }
}

#[cfg(not(windows))]
fn system() -> &'static str {
    let env = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    LANGS.iter().find(|l| env.starts_with(**l)).copied().unwrap_or("en")
}

pub fn tr(text: &'static str) -> &'static str {
    tr_in(CURRENT.load(Ordering::Relaxed), text)
}

fn tr_in(index: usize, text: &'static str) -> &'static str {
    if index == 0 {
        return text;
    }
    DICT.iter().find(|(uk, _)| *uk == text).map(|(_, row)| row[index - 1]).unwrap_or(text)
}

pub fn trf(text: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = tr(text).to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

const DICT: &[(&str, [&str; 2])] = &[
    ("Показати Nota", ["Show Nota", "Показать Nota"]),
    ("Невірний ключ синхронізації", ["Invalid sync key", "Неверный ключ синхронизации"]),
    ("Міні-плеєр", ["Mini player", "Мини-плеер"]),
    ("Пауза / відтворення", ["Play / pause", "Пауза / воспроизведение"]),
    ("Наступний трек", ["Next track", "Следующий трек"]),
    ("Попередній трек", ["Previous track", "Предыдущий трек"]),
    ("Вікно YouTube Music (вхід в акаунт)", ["YouTube Music window (sign in)", "Окно YouTube Music (вход в аккаунт)"]),
    ("Вийти", ["Quit", "Выйти"]),
    ("Відтворити", ["Play", "Воспроизвести"]),
    ("Пауза", ["Pause", "Пауза"]),
    ("Nota – вхід у YouTube Music", ["Nota – sign in to YouTube Music", "Nota – вход в YouTube Music"]),
    ("Nota – міні-плеєр", ["Nota – mini player", "Nota – мини-плеер"]),
    ("Монітор {number} · {size}", ["Monitor {number} · {size}", "Монитор {number} · {size}"]),
    ("Не дочекались дозволу на сторінці Last.fm", ["Timed out waiting for access on the Last.fm page", "Не дождались разрешения на странице Last.fm"]),
    ("невідомий запит", ["unknown request", "неизвестный запрос"]),
    (
        "YouTube Music не відповідає – перевір інтернет або вхід в акаунт",
        ["YouTube Music is not responding – check your internet connection or sign-in", "YouTube Music не отвечает – проверь интернет или вход в аккаунт"],
    ),
    ("YouTube Music не відповів вчасно", ["YouTube Music did not respond in time", "YouTube Music не ответил вовремя"]),
    ("невідоме налаштування: {key}", ["unknown setting: {key}", "неизвестная настройка: {key}"]),
    ("завелика тривалість переходу", ["crossfade is too long", "слишком долгий переход"]),
    ("невідомий пресет", ["unknown preset", "неизвестный пресет"]),
    ("невідомий ефект", ["unknown effect", "неизвестный эффект"]),
    ("Локальні файли зараз недоступні", ["Local files are not available now", "Локальные файлы сейчас недоступны"]),
    ("Це локальний файл – у YouTube Music його немає", ["This is a local file – it is not on YouTube Music", "Это локальный файл – в YouTube Music его нет"]),
    ("Ця тека вже є в списку", ["This folder is already in the list", "Эта папка уже есть в списке"]),
    ("файл на ПК", ["file on this PC", "файл на ПК"]),
    ("погані смуги еквалайзера", ["invalid equalizer bands", "неверные полосы эквалайзера"]),
    ("назва пресету – від 1 до 30 символів", ["preset name must be 1 to 30 characters", "название пресета – от 1 до 30 символов"]),
    ("забагато власних пресетів", ["too many custom presets", "слишком много своих пресетов"]),
    ("помилка запиту", ["request failed", "ошибка запроса"]),
    ("не той трек", ["invalid track", "неверный трек"]),
    (
        "Сервер пульта вимкнено (remote_port = 0 у config.json)",
        ["The remote server is off (remote_port = 0 in config.json)", "Сервер пульта выключен (remote_port = 0 в config.json)"],
    ),
    ("ПК не в мережі", ["The PC is not connected to a network", "ПК не в сети"]),
    ("погане посилання", ["invalid link", "неверная ссылка"]),
    ("не та адреса", ["address not allowed", "недопустимый адрес"]),
    ("завелика картинка", ["image is too large", "слишком большая картинка"]),
    ("порожня картинка", ["empty image", "пустая картинка"]),
    ("журнал статистики недоступний", ["stats log is unavailable", "журнал статистики недоступен"]),
    ("ця дія доступна лише на ПК", ["this action is only available on the PC", "это действие доступно только на ПК"]),
    ("невідомий трек", ["unknown track", "неизвестный трек"]),
    ("невідома оцінка", ["unknown rating", "неизвестная оценка"]),
    ("не вдалося змінити автозапуск: {err}", ["could not change autostart: {err}", "не удалось изменить автозапуск: {err}"]),
    ("невідомий режим", ["unknown mode", "неизвестный режим"]),
    ("невідома мова", ["unknown language", "неизвестный язык"]),
    ("Немає зв'язку з перекладачем", ["Cannot reach the translator", "Нет связи с переводчиком"]),
    ("Перекладач відповів {status}", ["The translator replied {status}", "Переводчик ответил {status}"]),
    ("Перекладач відповів незрозуміло", ["The translator sent an unreadable reply", "Переводчик ответил непонятно"]),
    ("Немає зв'язку з Last.fm", ["Cannot reach Last.fm", "Нет связи с Last.fm"]),
    ("Last.fm відповів незрозуміло", ["Last.fm sent an unreadable reply", "Last.fm ответил непонятно"]),
    ("помилка", ["error", "ошибка"]),
    ("Last.fm не дав токен", ["Last.fm did not return a token", "Last.fm не дал токен"]),
    ("Last.fm не дав ключ сесії", ["Last.fm did not return a session key", "Last.fm не дал ключ сессии"]),
    (
        "Немає зв'язку з YouTube Music – пробую знову",
        ["No connection to YouTube Music – retrying", "Нет связи с YouTube Music – пробую снова"],
    ),
    ("Черга заповнена", ["The queue is full", "Очередь заполнена"]),
    ("Черга змінилась – спробуй ще раз", ["The queue has changed – try again", "Очередь изменилась – попробуй ещё раз"]),
    ("Відкрити журнал", ["Open log", "Открыть журнал"]),
    ("ПК", ["PC", "ПК"]),
    ("Телефон", ["Phone", "Телефон"]),
    ("ПК уже чекає на підтвердження іншого телефона", ["The PC is already waiting to confirm another phone", "ПК уже ждёт подтверждения другого телефона"]),
    ("На ПК не дозволили", ["Access was denied on the PC", "На ПК не разрешили"]),
    ("На ПК ніхто не відповів", ["Nobody answered on the PC", "На ПК никто не ответил"]),
    ("Відскануй QR-код у Nota на ПК:", ["Scan the QR code in Nota on your PC:", "Отсканируй QR-код в Nota на ПК:"]),
    ("кнопка «Пульт з телефона» вгорі.", ["the “Phone remote” button at the top.", "кнопка «Пульт с телефона» вверху."]),
    ("Оновлення не знайдено", ["No updates found", "Обновлений не найдено"]),
    ("Не вдалося оновити: {error}", ["Update failed: {error}", "Не удалось обновить: {error}"]),
    ("Браузер", ["Browser", "Браузер"]),
    ("Браузер ({platform})", ["Browser ({platform})", "Браузер ({platform})"]),
    ("Забагато спроб – зачекай кілька секунд", ["Too many attempts – wait a few seconds", "Слишком много попыток – подожди несколько секунд"]),
    ("Забагато запитів – зачекай кілька секунд", ["Too many requests – wait a few seconds", "Слишком много запросов – подожди несколько секунд"]),
    ("Запит на підключення застарів – спробуй ще раз", ["The connection request has expired – try again", "Запрос на подключение устарел – попробуй ещё раз"]),
    (
        "Перевір, що на ПК той самий код, і натисни там «Дозволити»",
        ["Check that the PC shows the same code and press “Allow” there", "Проверь, что на ПК тот же код, и нажми там «Разрешить»"],
    ),
    ("Або попроси доступ з цього браузера", ["Or request access from this browser", "Или запроси доступ из этого браузера"]),
    ("Один гість може додати до {count} пісень", ["One guest can add up to {count} songs", "Один гость может добавить до {count} песен"]),
    ("Вечірку завершено або посилання застаріло.", ["The party is over or the link has expired.", "Вечеринка завершена или ссылка устарела."]),
    ("Попроси господаря показати новий QR-код.", ["Ask the host to show a new QR code.", "Попроси хозяина показать новый QR-код."]),
    ("підпис оновлення пошкоджений", ["the update signature is damaged", "подпись обновления повреждена"]),
    (
        "підпис оновлення не збігається – файл підмінено або пошкоджено",
        ["the update signature does not match – the file was replaced or damaged", "подпись обновления не совпадает – файл подменён или повреждён"],
    ),
    (
        "Оновлення встановлено, але Nota не перезапустилась: {error}",
        ["The update is installed, but Nota did not restart: {error}", "Обновление установлено, но Nota не перезапустилась: {error}"],
    ),
    ("нема зв'язку з GitHub: {error}", ["no connection to GitHub: {error}", "нет связи с GitHub: {error}"]),
    (
        "GitHub тимчасово обмежив перевірки – спробуй за годину",
        ["GitHub is temporarily limiting checks – try again in an hour", "GitHub временно ограничил проверки – попробуй через час"],
    ),
    ("GitHub відповів {status}", ["GitHub replied {status}", "GitHub ответил {status}"]),
    ("незрозуміла відповідь GitHub: {error}", ["unexpected reply from GitHub: {error}", "непонятный ответ GitHub: {error}"]),
    (
        "у релізі {version} нема підписаного архіву для Windows",
        ["release {version} has no signed Windows archive", "в релизе {version} нет подписанного архива для Windows"],
    ),
    ("Ти вийшов із «Слухати разом»", ["You left Listen along", "Ты вышел из «Слушать вместе»"]),
    ("Не вдалося створити кімнату: {error}", ["Couldn't create a room: {error}", "Не удалось создать комнату: {error}"]),
    ("Сервер «Слухати разом» відповів щось незрозуміле", ["The Listen along server sent an unexpected reply", "Сервер «Слушать вместе» ответил что-то непонятное"]),
    ("Погане посилання на «Слухати разом»", ["Bad Listen along link", "Плохая ссылка на «Слушать вместе»"]),
    ("Кімнату закрито – почни «Слухати разом» знову", ["The room is closed – start Listen along again", "Комната закрыта – начни «Слушать вместе» снова"]),
    ("Кімнату не знайдено – можливо, хост уже завершив", ["Room not found – the host may have ended it", "Комната не найдена – возможно, хост уже завершил"]),
    ("У кімнаті вже забагато слухачів", ["The room already has too many listeners", "В комнате уже слишком много слушателей"]),
    ("Хост завершив «Слухати разом»", ["The host ended Listen along", "Хост завершил «Слушать вместе»"]),
    ("Хост не повертається – виходжу з «Слухати разом»", ["The host isn't coming back – leaving Listen along", "Хост не возвращается – выхожу из «Слушать вместе»"]),
    ("Кімнату вже створюю…", ["Already creating a room…", "Комнату уже создаю…"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_rows_filled() {
        for (i, (uk, row)) in DICT.iter().enumerate() {
            assert!(DICT[..i].iter().all(|(other, _)| other != uk), "двічі: {uk}");
            assert!(row.iter().all(|t| !t.is_empty() && !t.contains('—')), "{uk}");
        }
    }

    #[test]
    fn lookup_and_fallback() {
        assert_eq!(tr_in(1, "Вийти"), "Quit");
        assert_eq!(tr_in(2, "Вийти"), "Выйти");
        assert_eq!(tr_in(0, "Вийти"), "Вийти");
        assert_eq!(tr_in(1, "немає такого"), "немає такого");
        assert_eq!(effective("ru"), "ru");
        assert!(LANGS.contains(&effective("")));
        assert!(LANGS.contains(&effective("de")));
        assert!(valid("") && valid("en") && !valid("pl") && !valid("de"));
    }

    #[test]
    fn placeholders_survive_translation() {
        for (uk, row) in DICT {
            let names: Vec<&str> = uk.split('{').skip(1).filter_map(|s| s.split('}').next()).collect();
            for t in row {
                assert!(names.iter().all(|n| t.contains(&format!("{{{n}}}"))), "{t}");
            }
        }
    }
}
