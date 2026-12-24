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

pub(crate) fn tr_in(index: usize, text: &'static str) -> &'static str {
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
    ("Файл не знайдено", ["The file was not found", "Файл не найден"]),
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
    ("Таймер сну – від 1 до {max} хвилин", ["The sleep timer takes 1 to {max} minutes", "Таймер сна – от 1 до {max} минут"]),
    ("Цю чергу вже не повернути", ["This queue can no longer be restored", "Эту очередь уже не вернуть"]),
    ("Кімнату вже створюю…", ["Already creating a room…", "Комнату уже создаю…"]),
    ("Увійди в Spotify ще раз", ["Sign in to Spotify again", "Войди в Spotify ещё раз"]),
    (
        "Вхід у Spotify більше не діє – увійди знову",
        ["Your Spotify sign-in has expired – sign in again", "Вход в Spotify больше не действует – войди снова"],
    ),
    (
        "Spotify не знає такого Client ID – перевір його в Dashboard",
        ["Spotify doesn't know this Client ID – check it in the Dashboard", "Spotify не знает такого Client ID – проверь его в Dashboard"],
    ),
    ("Ти не дозволив доступ на сторінці Spotify", ["You didn't allow access on the Spotify page", "Ты не разрешил доступ на странице Spotify"]),
    ("Spotify відхилив запит – спробуй увійти ще раз", ["Spotify rejected the request – try signing in again", "Spotify отклонил запрос – попробуй войти ещё раз"]),
    ("Вхід у Spotify скасовано", ["Spotify sign-in cancelled", "Вход в Spotify отменён"]),
    (
        "Не дочекались відповіді зі сторінки Spotify. Якщо там була помилка, перевір Client ID і Redirect URI",
        [
            "No answer came from the Spotify page. If it showed an error, check the Client ID and Redirect URI",
            "Не дождались ответа со страницы Spotify. Если там была ошибка, проверь Client ID и Redirect URI",
        ],
    ),
    ("Не вдалося відкрити локальну адресу для входу", ["Couldn't open a local address for sign-in", "Не удалось открыть локальный адрес для входа"]),
    (
        "Windows не дала зберегти вхід у Credential Manager",
        ["Windows didn't let Nota save the sign-in in Credential Manager", "Windows не дала сохранить вход в Credential Manager"],
    ),
    ("Немає зв'язку зі Spotify", ["No connection to Spotify", "Нет связи со Spotify"]),
    (
        "Цього акаунта немає в застосунку Spotify: власник Client ID має додати твій email у Dashboard → User Management",
        [
            "This account isn't on the Spotify app's list: the owner of the Client ID has to add your email in Dashboard → User Management",
            "Этого аккаунта нет в приложении Spotify: владелец Client ID должен добавить твой email в Dashboard → User Management",
        ],
    ),
    (
        "Власник цього Client ID не має Spotify Premium, тому Spotify не пускає застосунок",
        ["The owner of this Client ID has no Spotify Premium, so Spotify blocks the app", "У владельца этого Client ID нет Spotify Premium, поэтому Spotify не пускает приложение"],
    ),
    ("Spotify не дає доступу до цього", ["Spotify doesn't give access to this", "Spotify не даёт к этому доступа"]),
    ("Spotify цього не знайшов", ["Spotify couldn't find this", "Spotify этого не нашёл"]),
    (
        "Забагато запитів до Spotify – спробуй за {seconds} с",
        ["Too many requests to Spotify – try again in {seconds} s", "Слишком много запросов к Spotify – попробуй через {seconds} с"],
    ),
    (
        "Ліміт запитів Spotify вичерпано – спробуй за {minutes} хв",
        ["The Spotify request quota is used up – try again in {minutes} min", "Лимит запросов Spotify исчерпан – попробуй через {minutes} мин"],
    ),
    ("Spotify зараз не працює (HTTP {status})", ["Spotify is down right now (HTTP {status})", "Spotify сейчас не работает (HTTP {status})"]),
    (
        "Client ID – це 32 символи (цифри й літери a–f) зі сторінки твого застосунку в Dashboard",
        ["A Client ID is 32 characters (digits and letters a–f) from your app's page in the Dashboard", "Client ID – это 32 символа (цифры и буквы a–f) со страницы твоего приложения в Dashboard"],
    ),
    ("Готово. Закрий вкладку й повертайся в Nota.", ["Done. Close this tab and go back to Nota.", "Готово. Закрой вкладку и возвращайся в Nota."]),
    (
        "Доступ не дозволено. Повернись у Nota й спробуй ще раз.",
        ["Access wasn't allowed. Go back to Nota and try again.", "Доступ не разрешён. Вернись в Nota и попробуй ещё раз."],
    ),
    (
        "Spotify не завершив вхід. Повернись у Nota й спробуй ще раз.",
        ["Spotify didn't finish the sign-in. Go back to Nota and try again.", "Spotify не завершил вход. Вернись в Nota и попробуй ещё раз."],
    ),
    (
        "Це посилання входу вже не діє. Почни вхід у Nota знову.",
        ["This sign-in link no longer works. Start signing in from Nota again.", "Эта ссылка входа уже не действует. Начни вход в Nota заново."],
    ),
    ("невідомий сервіс", ["unknown service", "неизвестный сервис"]),
    (
        "Зараз увімкнено Spotify – перемкнись на YouTube Music",
        ["Spotify is on now – switch to YouTube Music", "Сейчас включён Spotify – переключись на YouTube Music"],
    ),
    (
        "Зі Spotify це не працює – перемкнись на YouTube Music",
        ["This doesn't work with Spotify – switch to YouTube Music", "Со Spotify это не работает – переключись на YouTube Music"],
    ),
    (
        "Для режиму Spotify потрібен ще один вхід – з дозволом на відтворення",
        ["Spotify mode needs one more sign-in, with permission to play", "Для режима Spotify нужен ещё один вход – с разрешением на воспроизведение"],
    ),
    ("Без Spotify Premium слухати в Nota не можна", ["Listening in Nota needs Spotify Premium", "Без Spotify Premium слушать в Nota нельзя"]),
    (
        "Без Premium звук є лише в самому Spotify. Відкриваю трек там – натисни відтворення",
        ["Without Premium there is sound only in Spotify itself. Opening the track there – press play", "Без Premium звук есть только в самом Spotify. Открываю трек там – нажми воспроизведение"],
    ),
    (
        "Щоб ставити вподобання й зберігати плейлисти, увійди у Spotify ще раз і дозволь зміни",
        ["To like tracks and save playlists, sign in to Spotify again and allow changes", "Чтобы ставить лайки и сохранять плейлисты, войди в Spotify ещё раз и разреши изменения"],
    ),
    (
        "Плеєр Spotify не під'єднався – перевір інтернет і спробуй ще раз",
        ["The Spotify player didn't connect – check your internet and try again", "Плеер Spotify не подключился – проверь интернет и попробуй ещё раз"],
    ),
    (
        "Windows не підготувала захищене відтворення для Spotify – спробуй ще раз за хвилину",
        ["Windows hasn't prepared protected playback for Spotify – try again in a minute", "Windows не подготовила защищённое воспроизведение для Spotify – попробуй ещё раз через минуту"],
    ),
    ("Spotify не бачить плеєр Nota – спробуй ще раз", ["Spotify can't see the Nota player – try again", "Spotify не видит плеер Nota – попробуй ещё раз"]),
    ("Spotify не почав грати цей трек", ["Spotify didn't start this track", "Spotify не начал играть этот трек"]),
    ("Імпорт скасовано", ["Import cancelled", "Импорт отменён"]),
    ("Файл порожній", ["The file is empty", "Файл пустой"]),
    ("Файл завеликий для плейлиста", ["The file is too big for a playlist", "Файл слишком большой для плейлиста"]),
    (
        "Не вдалося прочитати файл – збережи його як CSV у кодуванні UTF-8",
        ["Couldn't read the file – save it as CSV in UTF-8", "Не удалось прочитать файл – сохрани его как CSV в кодировке UTF-8"],
    ),
    (
        "У першому рядку файлу мають бути назви колонок: щонайменше «Track Name» і «Artist Name(s)»",
        ["The first line of the file must name the columns: at least “Track Name” and “Artist Name(s)”", "В первой строке файла должны быть названия колонок: как минимум «Track Name» и «Artist Name(s)»"],
    ),
    ("У файлі немає жодної пісні", ["There are no songs in the file", "В файле нет ни одной песни"]),
    ("Дай плейлисту назву", ["Give the playlist a name", "Дай плейлисту название"]),
    ("Не вибрано жодного треку", ["No tracks selected", "Не выбран ни один трек"]),
    ("Плейлист уже створюється", ["The playlist is already being created", "Плейлист уже создаётся"]),
    ("Настрої", ["Moods", "Настроения"]),
    ("Жанри", ["Genres", "Жанры"]),
    ("Енергія", ["Energy", "Энергия"]),
    ("Релакс", ["Chill", "Релакс"]),
    ("Фокус", ["Focus", "Фокус"]),
    ("Вечірка", ["Party", "Вечеринка"]),
    ("Сон", ["Sleep", "Сон"]),
    ("Романтика", ["Romance", "Романтика"]),
    ("Сумне", ["Sad", "Грустное"]),
    ("Гарний настрій", ["Feel good", "Хорошее настроение"]),
    ("У дорогу", ["Road trip", "В дорогу"]),
    ("Українська музика", ["Ukrainian music", "Украинская музыка"]),
    ("Поп", ["Pop", "Поп"]),
    ("Рок", ["Rock", "Рок"]),
    ("Хіп-хоп", ["Hip-hop", "Хип-хоп"]),
    ("Електроніка", ["Electronic", "Электроника"]),
    ("Інді", ["Indie", "Инди"]),
    ("Метал", ["Metal", "Метал"]),
    ("Джаз", ["Jazz", "Джаз"]),
    ("Класика", ["Classical", "Классика"]),
    ("Фолк", ["Folk", "Фолк"]),
    ("Панк", ["Punk", "Панк"]),
    ("Соул", ["Soul", "Соул"]),
    ("Латина", ["Latin", "Латина"]),
    ("Реґі", ["Reggae", "Регги"]),
    ("Плейлисти", ["Playlists", "Плейлисты"]),
    ("Альбоми", ["Albums", "Альбомы"]),
    ("Треки", ["Tracks", "Треки"]),
    ("Виконавці", ["Artists", "Исполнители"]),
    (
        "Spotify заграв на іншому пристрої – ти вийшов із «Слухати разом»",
        ["Spotify started on another device – you left Listen along", "Spotify заиграл на другом устройстве – ты вышел из «Слушать вместе»"],
    ),
    ("Онови Nota, щоб чути треки зі Spotify", ["Update Nota to hear tracks from Spotify", "Обнови Nota, чтобы слышать треки из Spotify"]),
    ("Це запасна копія Nota – запусти Nota.exe", ["This is a backup copy of Nota – start Nota.exe", "Это запасная копия Nota – запусти Nota.exe"]),
    ("Слухати разом", ["Listen along", "Слушать вместе"]),
    ("Слухати у Spotify", ["Listen on Spotify", "Слушать в Spotify"]),
    ("Слухати в YouTube Music", ["Listen on YouTube Music", "Слушать в YouTube Music"]),
    ("Слухають разом: {n}", ["Listening together: {n}", "Слушают вместе: {n}"]),
    ("Слухає разом з {name}", ["Listening along with {name}", "Слушает вместе с {name}"]),
    ("Слухає разом з другом", ["Listening along with a friend", "Слушает вместе с другом"]),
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
