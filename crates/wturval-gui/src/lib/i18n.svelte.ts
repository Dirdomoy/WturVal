export type Lang = 'ru' | 'en';

const RU = {
  // Titlebar & shell
  appSubtitle: 'SpaceMouse Enterprise',
  stopDaemon: 'Остановить демон',
  stopping: 'Остановка...',
  startDaemon: 'Запустить демон',
  starting: 'Запуск...',
  hidTipOk: 'Фоновая служба работает, SpaceMouse подключена',
  hidTipWarn: 'Фоновая служба работает, но мышь не подключена по USB',
  hidTipOff: 'Нажмите «Запустить демон», чтобы включить управление и экран',
  hidConnected: 'Мышь подключена',
  hidNotFound: 'Мышь не найдена',
  daemonOff: 'Служба выключена',
  winMinimize: 'Свернуть окно',
  winMinimizeTitle: 'Свернуть',
  winRestore: 'Восстановить окно',
  winMaximize: 'Развернуть окно',
  winRestoreTitle: 'Восстановить',
  winMaximizeTitle: 'Развернуть',
  winClose: 'Закрыть окно',
  winCloseTitle: 'Закрыть',
  langTip: 'Язык интерфейса',

  // Sidebar & navigation
  navTitle: 'Судовой журнал',
  navAria: 'Разделы конфигуратора',
  navButtons: 'Штурвал и кнопки',
  navLcd: 'Экран LCD',
  navAxes: 'Секстант 6DoF',
  navIntegrations: 'Интеграции',
  navDiagnostics: 'Диагностика',
  profiles: 'Профили',
  cancel: 'Отмена',
  newProfileBtn: '+ Новый',
  deleteProfileTitle: 'Удалить текущий профиль',
  profileNamePlaceholder: 'Имя профиля',
  ok: 'ОК',
  layer: 'Слой',
  layerHelp:
    'Слои — дополнительные раскладки кнопок внутри одного профиля (например, «Моделирование» и «Рендер»). Переключаются кнопкой на мыши.',
  addLayerBtn: '+ Слой',
  deleteLayerTitle: 'Удалить текущий слой',
  quietBrightness: 'Тихая яркость',
  quietBrightnessHelp:
    'Убирает тихий высокочастотный писк экрана: аппаратная подсветка остаётся на 100%, а яркость мягко регулируется через картинку (Silent PWM).',
  unsavedChanges: 'Есть несохранённые изменения',
  save: 'Сохранить',
  saving: 'Сохранение...',
  revert: 'Сброс',
  revertTitle: 'Сбросить изменения',
  loadingConfig: 'Загрузка конфигурации...',
  loadConfigError: 'Не удалось загрузить config.toml',
  retry: 'Повторить',
  modeOff: 'Выкл',

  // Store notifications & defaults
  toastSavedApplied: 'Сохранено и применено в демоне',
  toastSavedNoDaemon: 'Сохранено в config.toml (демон сейчас не запущен)',
  toastSaveError: 'Ошибка сохранения: {error}',
  toastReverted: 'Несохранённые изменения сброшены',
  toastDaemonOffline: 'Демон не отвечает на 127.0.0.1:38413',
  toastDaemonStopped: 'Демон остановлен',
  daemonStarted: 'Демон запущен',
  daemonAlreadyRunning: 'Демон уже запущен',
  daemonStartSent: 'Команда запуска отправлена (ожидаем готовности IPC)',
  defaultLayerMain: 'Основной',
  defaultLayerN: 'Слой {n}',

  // ButtonsView
  noLayersInProfile: 'В этом профиле нет слоёв.',
  waitingWindow: 'Ожидание окна',
  rLockTitle: 'Блокировка вращения камеры',
  tLockTitle: 'Блокировка сдвига и приближения',
  domTitle: 'Движение только по одной ведущей оси',
  ledTitle: 'Подсветка кольца на корпусе SpaceMouse',
  ledLabel: 'LED',
  on: 'Вкл',
  off: 'Выкл',
  buttonsHint: 'Нажмите на клавишу для настройки · крутите шайбу или штурвал',
  keyInspector: 'Инспектор клавиши',
  buttonN: 'Кнопка {n}',
  shortLabel: 'Короткое',
  longLabel: 'Долгое',
  lcdCaptionSection: 'Подпись на экране LCD',
  cellTextLabel: 'Текст ячейки {n}',
  cellIconLabel: 'Иконка (PNG / SVG)',
  cellIconBg: 'Фон иконки',
  chooseIcon: 'Выбрать...',
  clearIcon: 'Убрать иконку',
  noIconSelected: 'Без иконки',
  colorAria: 'Цвет {color}',
  shortPress: 'Короткое нажатие',
  longPress: 'Долгое нажатие',
  longPressWithLabel: 'Долгое нажатие ({label})',
  actionNone: 'Не назначено',
  actionMacroSummary: 'Макрос ({n} шагов)',
  actionMouseSummary: 'Мышь: {btn}',
  actionNextLayer: 'Следующий слой',
  actionSwitchLayerN: 'Слой {n}',
  actionLockRot: 'Блок вращения',
  actionLockTrans: 'Блок сдвига',
  actionDomAxis: 'Только 1 ось',
  actionLed: 'Подсветка',
  actionSpeed: 'Скорость',
  actionOpenGui: 'Окно WturVal',

  // ActionEditor
  clear: 'Очистить',
  actTypeNone: 'Не назначено',
  actTypeKey: 'Клавиша',
  actTypeCombo: 'Сочетание клавиш',
  actTypeMacro: 'Макрос',
  actTypeMouseClick: 'Клик мыши',
  actTypeNextLayer: 'Следующий слой',
  actTypeSwitchLayer: 'Переключить на слой',
  actTypeLockRot: 'Блокировка вращения',
  actTypeLockTrans: 'Блокировка перемещения',
  actTypeDomAxis: 'Только 1 ось (Доминантная)',
  actTypeToggleLed: 'Подсветка мыши',
  actTypeCycleSpeed: 'Переключить скорость',
  actTypeOpenConfig: 'Открыть окно WturVal',
  keyLabel: 'Клавиша',
  keyHelp:
    'Нажмите на поле, затем нажмите нужную клавишу на клавиатуре (работает при любой раскладке). Чтобы отменить, кликните в сторону.',
  mainKeyLabel: 'Основная клавиша',
  mainKeyHelp:
    'Нажмите на поле и затем нужную клавишу или сразу всё сочетание (например, Ctrl+Shift+S). Кнопки выше позволяют добавить или снять модификатор вручную.',
  mouseLmb: 'ЛКМ',
  mouseMmb: 'СКМ',
  mouseRmb: 'ПКМ',
  macroBadgeKey: 'Клавиша',
  macroBadgeCombo: 'Комбо',
  macroBadgeDelay: 'Пауза',
  macroMs: 'мс',
  macroDeleteStepAria: 'Удалить шаг',
  macroAddKey: '+ Клавиша',
  macroAddCombo: '+ Комбо',
  macroAddDelay: '+ Пауза',

  // KeyCapture
  keyCapturePlaceholder: 'Нажмите, чтобы задать',
  keyCaptureUnsupported: 'Не поддерживается',
  keyCapturePromptCombo: 'Нажмите сочетание…',
  keyCapturePromptKey: 'Нажмите клавишу…',
  keyCaptureHint: 'Нажать',

  // LcdSeaPreview
  staticMode: 'Статика',

  // LcdView
  lcdPreviewTitle: 'Предпросмотр экрана',
  refreshPreview: 'Обновить превью',
  lcdPreviewAlt: 'Превью встроенного экрана 640 на 150',
  lcdPreviewUnavailable: 'Предпросмотр недоступен',
  buoyColor: 'Цвет буйка',
  lcdStyleSection: 'Оформление экрана',
  lcdThemeLabel: 'Стиль экрана',
  lcdThemeAdmiralty: 'Адмиралтейство (волны)',
  lcdThemeClassic: 'Классика (плитки)',
  waveAnimation: 'Анимация волн',
  waveAnimationHelp:
    'Плавность фоновых волн на экране мыши. Во время вращения шайбы анимация автоматически ставится на паузу, чтобы не было задержек.',
  statusPosLabel: 'Положение строки статуса',
  statusPosBottomLeft: 'Снизу слева',
  statusPosBottomCenter: 'Снизу по центру',
  statusPosTop: 'Сверху',
  labelSize: 'Размер подписей',
  numSize: 'Размер номеров 1–12',
  numSizeHelp: 'Поставьте 0, чтобы скрыть кружки с номерами клавиш на экране.',
  hidden: 'Скрыт',
  brightnessAndSleep: 'Яркость и сон',
  noWhineBadge: 'Без писка',
  quietBrightnessLabel: 'Тихая яркость (без писка)',
  quietBrightnessFullHelp:
    'Убирает тихий высокочастотный писк экрана: аппаратная подсветка остаётся на 100%, а яркость снижается мягко через картинку.',
  screenBrightness: 'Яркость экрана',
  idleSleepLabel: 'Сон экрана (сек)',
  idleSleepHelp: 'Через сколько секунд бездействия экран погаснет. Поставьте 0, чтобы экран не выключался.',
  sleepLedOff: 'Гасить подсветку во сне',
  screensaverTitle: 'Заставка при простое',
  screensaverSubtitle: 'Поддерживаются JPG, PNG, GIF и видео (MP4, WebM, MKV, MOV, AVI)',
  enable: 'Включить',
  ssStartAfter: 'Запуск через (сек)',
  ssInterval: 'Интервал смены (сек)',
  ssFps: 'Частота кадров',
  ssFpsHelp: 'Ограничение плавности воспроизведения GIF и видео на экране мыши.',
  ssPlaceholder: 'Выберите файл или папку кнопками справа...',
  ssBrowseFile: 'Файл...',
  ssBrowseFolder: 'Папка...',
  add: 'Добавить',
  remove: 'Удалить',
  ssEmptyList: 'Список пуст — добавьте картинку, GIF, видео или папку.',

  // AxesView
  axisTx: 'Влево / Вправо',
  axisTy: 'Вверх / Вниз',
  axisTz: 'Вперёд / Назад',
  axisRx: 'Наклон вперёд / назад',
  axisRy: 'Крен влево / вправо',
  axisRz: 'Поворот вокруг оси',
  sextantTitle: 'Секстант 6DoF · {name}',
  sextantSubtitle: 'Скорость, плавность и поведение шайбы для выбранной программы',
  mode3d: '3D-режим',
  mode2d: '2D-скролл',
  modeDisabled: 'Выключено',
  modeHelp:
    '3D-режим — полное вращение и перемещение камеры в 3D-программах.\n2D-скролл — шайба работает как прокрутка в обычных окнах и браузере.\nВыключено — движение шайбы игнорируется, кнопки продолжают работать.',
  profileAppsLabel: 'Программы для профиля',
  profileAppsHelp:
    'Профиль включается сам при переходе в указанную программу (например, blender.exe). Если список пуст — профиль работает для всех остальных окон.',
  removeItemAria: 'Удалить {name}',
  pluginPortLabel: 'Порт плагина',
  pluginPortHelp: 'Локальный порт для связи с 3D-программой. Оставьте пустым — подбирается автоматически.',
  auto: 'Авто',
  responseCurveTitle: 'Кривая отклика',
  responseCurveHelp:
    'Показывает, как сила отклонения шайбы (внизу) превращается в скорость камеры (слева). Плавный изгиб в начале делает микродвижения точнее.',
  inputPct: 'Вход: {pct}%',
  curveChartAria: 'График кривой отклика 6DoF',
  curveChartDesc:
    'Показывает, насколько быстро движется камера при лёгком и сильном отклонении шайбы.',
  globalSpeed: 'Общая скорость',
  globalSpeedHelp:
    'Общий множитель скорости камеры. Увеличьте, если камера кажется медленной, или уменьшите для более точной работы.',
  deadzone: 'Мёртвая зона',
  deadzoneHelp:
    'Небольшая зона в центре шайбы, которая игнорируется. Помогает убрать случайные сдвиги камеры, когда рука просто лежит на шайбе.',
  curveLinear: 'Линейная',
  curveSmooth: 'Плавный старт',
  curveCustom: 'Своя',
  curveTypeHelp:
    'Линейная — скорость растёт равномерно.\nПлавный старт — в начале хода камера движется медленно и точно, а при сильном наклоне заметно ускоряется.\nСвоя — расставьте точки на графике для точной настройки отклика.',
  accelSmoothness: 'Плавность ускорения',
  accelSmoothnessHelp:
    'Меняет форму кривой на графике слева:\n• 1.0 — без ускорения (ровно);\n• 1.5–2.5 — точные микродвижения в начале и быстрый разгон при сильном наклоне;\n• ниже 1.0 — резкий отклик с самого лёгкого касания.',
  customPointsCount: 'Точек: {n} / 8',
  customPointsHint: 'Клик — добавить · Тяните — изменить · ПКМ — удалить',
  lockRotationHelp: 'Отключает повороты камеры — шайба будет только сдвигать и приближать сцену.',
  lockTranslationHelp: 'Отключает перемещение и приближение — шайба будет только вращать объект.',
  dominantAxisHelp:
    'Камера движется только в одном направлении, куда вы сильнее всего отклонили шайбу — удобно для ровного сдвига без случайного наклона.',
  perAxisTitle: 'Чувствительность и инверсия по осям',
  perAxisHelp:
    'Тонкая настройка скорости для каждого движения отдельно. Галочка «Инверсия» меняет направление оси на противоположное.',
  invert: 'Инверсия',

  // IntegrationsView
  intTitle: 'Интеграции с 3D-приложениями',
  intSubtitle: 'Подключение SpaceMouse к 3D-программам напрямую, без установки 3DxWare',
  rescan: 'Пересканировать',
  intInstalled: 'Установлено',
  intNotInstalled: 'Не установлено',
  intNotFound: 'Не найдено',
  intArtifactMissing: 'Плагин не найден',
  intInstalling: 'Установка...',
  intUpdate: 'Обновить',
  intInstall: 'Установить',
  godotProject: 'Проект Godot',
  intBlenderInstalled: 'Плагин установлен в Blender',
  intBlenderReady: 'Требуется установить плагин',
  intGodotNone: 'Проекты Godot не найдены',
  intGodotFound: 'Найдено проектов: {n}',
  intBridgeInstalled: 'Мост WturVal установлен в папку приложения',
  intBridgeReady: 'Готово к установке (могут потребоваться права администратора)',
  intPlasticityMissing: 'Папка C:\\Program Files\\Plasticity\\app-* не найдена',
  intNomadMissing: 'Папка C:\\Program Files\\Nomad Sculpt не найдена',

  // DiagnosticsView
  diagTitle: 'Диагностика в реальном времени',
  diagSubtitle: 'Текущее состояние службы, мыши и датчиков',
  diagDaemonDownTitle: 'Демон сейчас не запущен',
  diagDaemonDownDesc:
    'Запустите демон, чтобы видеть статус мыши, активное окно и движение осей. Редактирование и сохранение настроек работают и без него.',
  diagDeviceSection: 'Состояние устройства и профилей',
  diagUsbHid: 'USB HID (MI_01)',
  diagLcd: 'Экран LCD (MI_00)',
  diagConnected: 'Подключено',
  diagDisconnected: 'Нет связи',
  diagActiveProcess: 'Активный процесс',
  diagProfileLayer: 'Профиль / слой',
  diagHidGap: 'HID интервал',
  diagHidGapHelp: 'Среднее время между пакетами сенсора при движении шайбы (в норме около 16 мс).',
  diagHidPeak: 'Пик HID (3с)',
  diagHidPeakHelp:
    'Максимальная задержка между пакетами сенсора за последние 3 секунды (в норме до 25 мс).',
  diagBurstFifo: 'Burst FIFO (3с)',
  diagBurstFifoHelp: 'Максимум пакетов, накопившихся в очереди USB за раз (в норме 1–2 пакета).',
  diagLcdBulk: 'LCD USB bulk',
  diagLcdBulkHelp: 'Время отправки и сжатый размер последнего кадра, переданного на экран мыши.',
  diagMsUnit: '{v} мс',
  diagPktUnit: '{n} пак.',
  diagKbUnit: '{v} КБ',
  diagModeBadge: 'Режим: {phase}',
  diagPhaseActive: 'Активен',
  diagPhaseSleep: 'Сон',
  diagPhaseScreensaver: 'Заставка',
  diagAxesSection: 'Отклонение осей 6DoF',
  diagPressedTitle: 'Нажатые кнопки',
  diagPressedActive: '{n} активных',
  diagPressedEmpty: 'Нажмите любую кнопку на SpaceMouse для проверки.',
  diagConfigPath: 'Конфиг:',
} as const;

export type MessageKey = keyof typeof RU;

const EN: Record<MessageKey, string> = {
  // Titlebar & shell
  appSubtitle: 'SpaceMouse Enterprise',
  stopDaemon: 'Stop Daemon',
  stopping: 'Stopping...',
  startDaemon: 'Start Daemon',
  starting: 'Starting...',
  hidTipOk: 'Background service running, SpaceMouse connected',
  hidTipWarn: 'Background service running, but mouse is not connected via USB',
  hidTipOff: 'Click "Start Daemon" to enable controls and LCD screen',
  hidConnected: 'Mouse connected',
  hidNotFound: 'Mouse not found',
  daemonOff: 'Service stopped',
  winMinimize: 'Minimize window',
  winMinimizeTitle: 'Minimize',
  winRestore: 'Restore window',
  winMaximize: 'Maximize window',
  winRestoreTitle: 'Restore',
  winMaximizeTitle: 'Maximize',
  winClose: 'Close window',
  winCloseTitle: 'Close',
  langTip: 'Interface language',

  // Sidebar & navigation
  navTitle: 'Ship Log',
  navAria: 'Configurator sections',
  navButtons: 'Helm & Buttons',
  navLcd: 'LCD Screen',
  navAxes: '6DoF Sextant',
  navIntegrations: 'Integrations',
  navDiagnostics: 'Diagnostics',
  profiles: 'Profiles',
  cancel: 'Cancel',
  newProfileBtn: '+ New',
  deleteProfileTitle: 'Delete current profile',
  profileNamePlaceholder: 'Profile name',
  ok: 'OK',
  layer: 'Layer',
  layerHelp:
    'Layers are extra button layouts inside one profile (e.g. Modeling and Render). Switch with a mouse button.',
  addLayerBtn: '+ Layer',
  deleteLayerTitle: 'Delete current layer',
  quietBrightness: 'Silent Brightness',
  quietBrightnessHelp:
    'Removes faint high-pitched coil whine: hardware backlight stays at 100%, while brightness is smoothly scaled in the image (Silent PWM).',
  unsavedChanges: 'Unsaved changes',
  save: 'Save',
  saving: 'Saving...',
  revert: 'Reset',
  revertTitle: 'Discard unsaved changes',
  loadingConfig: 'Loading configuration...',
  loadConfigError: 'Failed to load config.toml',
  retry: 'Retry',
  modeOff: 'Off',

  // Store notifications & defaults
  toastSavedApplied: 'Saved and applied in daemon',
  toastSavedNoDaemon: 'Saved to config.toml (daemon is not running)',
  toastSaveError: 'Save error: {error}',
  toastReverted: 'Unsaved changes discarded',
  toastDaemonOffline: 'Daemon is not responding on 127.0.0.1:38413',
  toastDaemonStopped: 'Daemon stopped',
  daemonStarted: 'Daemon started',
  daemonAlreadyRunning: 'Daemon is already running',
  daemonStartSent: 'Launch command sent (waiting for IPC)',
  defaultLayerMain: 'Main',
  defaultLayerN: 'Layer {n}',

  // ButtonsView
  noLayersInProfile: 'This profile has no layers.',
  waitingWindow: 'Waiting for window',
  rLockTitle: 'Lock camera rotation',
  tLockTitle: 'Lock pan and zoom',
  domTitle: 'Move along the single dominant axis only',
  ledTitle: 'SpaceMouse puck LED ring',
  ledLabel: 'LED',
  on: 'On',
  off: 'Off',
  buttonsHint: 'Click a key to configure · twist puck or helm',
  keyInspector: 'Key Inspector',
  buttonN: 'Button {n}',
  shortLabel: 'Short',
  longLabel: 'Long',
  lcdCaptionSection: 'LCD Screen Label',
  cellTextLabel: 'Cell {n} text',
  cellIconLabel: 'Icon (PNG / SVG)',
  cellIconBg: 'Icon background',
  chooseIcon: 'Choose...',
  clearIcon: 'Clear icon',
  noIconSelected: 'No icon',
  colorAria: 'Color {color}',
  shortPress: 'Short Press',
  longPress: 'Long Press',
  longPressWithLabel: 'Long Press ({label})',
  actionNone: 'Unassigned',
  actionMacroSummary: 'Macro ({n} steps)',
  actionMouseSummary: 'Mouse: {btn}',
  actionNextLayer: 'Next layer',
  actionSwitchLayerN: 'Layer {n}',
  actionLockRot: 'Lock rotation',
  actionLockTrans: 'Lock pan/zoom',
  actionDomAxis: 'Single axis',
  actionLed: 'LED ring',
  actionSpeed: 'Cycle speed',
  actionOpenGui: 'WturVal Window',

  // ActionEditor
  clear: 'Clear',
  actTypeNone: 'Unassigned',
  actTypeKey: 'Key',
  actTypeCombo: 'Key Combo',
  actTypeMacro: 'Macro',
  actTypeMouseClick: 'Mouse Click',
  actTypeNextLayer: 'Next Layer',
  actTypeSwitchLayer: 'Switch to Layer',
  actTypeLockRot: 'Lock Rotation',
  actTypeLockTrans: 'Lock Translation',
  actTypeDomAxis: 'Single Axis (Dominant)',
  actTypeToggleLed: 'Toggle LED',
  actTypeCycleSpeed: 'Cycle Speed',
  actTypeOpenConfig: 'Open WturVal Window',
  keyLabel: 'Key',
  keyHelp:
    'Click the field, then press the desired key on your keyboard (works on any layout). Click outside to cancel.',
  mainKeyLabel: 'Main Key',
  mainKeyHelp:
    'Click the field and press a key or the full shortcut (e.g. Ctrl+Shift+S). The buttons above let you toggle modifiers manually.',
  mouseLmb: 'LMB',
  mouseMmb: 'MMB',
  mouseRmb: 'RMB',
  macroBadgeKey: 'Key',
  macroBadgeCombo: 'Combo',
  macroBadgeDelay: 'Delay',
  macroMs: 'ms',
  macroDeleteStepAria: 'Delete step',
  macroAddKey: '+ Key',
  macroAddCombo: '+ Combo',
  macroAddDelay: '+ Delay',

  // KeyCapture
  keyCapturePlaceholder: 'Click to bind',
  keyCaptureUnsupported: 'Unsupported key',
  keyCapturePromptCombo: 'Press shortcut…',
  keyCapturePromptKey: 'Press a key…',
  keyCaptureHint: 'Press',

  // LcdSeaPreview
  staticMode: 'Static',

  // LcdView
  lcdPreviewTitle: 'Screen Preview',
  refreshPreview: 'Refresh Preview',
  lcdPreviewAlt: 'Built-in 640x150 LCD preview',
  lcdPreviewUnavailable: 'Preview unavailable',
  buoyColor: 'Buoy Color',
  lcdStyleSection: 'Screen Appearance',
  lcdThemeLabel: 'Screen Style',
  lcdThemeAdmiralty: 'Admiralty (Waves)',
  lcdThemeClassic: 'Classic (Tiles)',
  waveAnimation: 'Wave Animation',
  waveAnimationHelp:
    'Frame rate of background waves on the mouse LCD. Pauses automatically while moving the puck so there is zero input lag.',
  statusPosLabel: 'Status Bar Position',
  statusPosBottomLeft: 'Bottom Left',
  statusPosBottomCenter: 'Bottom Center',
  statusPosTop: 'Top',
  labelSize: 'Label Size',
  numSize: 'Key Numbers 1–12 Size',
  numSizeHelp: 'Set to 0 to hide the numbered buoy badges on the screen.',
  hidden: 'Hidden',
  brightnessAndSleep: 'Brightness & Sleep',
  noWhineBadge: 'No Whine',
  quietBrightnessLabel: 'Silent Brightness (No Whine)',
  quietBrightnessFullHelp:
    'Eliminates faint high-frequency coil whine: hardware backlight stays at 100% while brightness is scaled smoothly in software.',
  screenBrightness: 'Screen Brightness',
  idleSleepLabel: 'Screen Sleep (sec)',
  idleSleepHelp: 'Seconds of inactivity before the LCD turns off. Set to 0 to keep it always on.',
  sleepLedOff: 'Turn off LED on sleep',
  screensaverTitle: 'Idle Screensaver',
  screensaverSubtitle: 'Supports JPG, PNG, GIF, and video (MP4, WebM, MKV, MOV, AVI)',
  enable: 'Enable',
  ssStartAfter: 'Start after (sec)',
  ssInterval: 'Slide interval (sec)',
  ssFps: 'Frame rate',
  ssFpsHelp: 'Playback FPS cap for GIF and video screensavers on the mouse LCD.',
  ssPlaceholder: 'Choose a file or folder using the buttons on the right...',
  ssBrowseFile: 'File...',
  ssBrowseFolder: 'Folder...',
  add: 'Add',
  remove: 'Remove',
  ssEmptyList: 'List is empty — add an image, GIF, video, or folder.',

  // AxesView
  axisTx: 'Left / Right',
  axisTy: 'Up / Down',
  axisTz: 'Forward / Back',
  axisRx: 'Tilt Forward / Back',
  axisRy: 'Roll Left / Right',
  axisRz: 'Spin / Twist',
  sextantTitle: '6DoF Sextant · {name}',
  sextantSubtitle: 'Speed, response curve, and puck behavior for the selected app',
  mode3d: '3D Mode',
  mode2d: '2D Scroll',
  modeDisabled: 'Disabled',
  modeHelp:
    '3D Mode — full 6DoF camera rotation and translation in 3D apps.\n2D Scroll — puck scrolls normal windows and browsers.\nDisabled — puck movement is ignored while buttons still work.',
  profileAppsLabel: 'Profile Applications',
  profileAppsHelp:
    'Profile activates automatically when switching to a listed executable (e.g. blender.exe). An empty list acts as the fallback for all other windows.',
  removeItemAria: 'Remove {name}',
  pluginPortLabel: 'Plugin Port',
  pluginPortHelp: 'Local UDP port for 3D app communication. Leave blank for automatic selection.',
  auto: 'Auto',
  responseCurveTitle: 'Response Curve',
  responseCurveHelp:
    'Maps puck deflection (bottom) to camera speed (left). A gentle slope at the start improves precision for micro-movements.',
  inputPct: 'Input: {pct}%',
  curveChartAria: '6DoF response curve chart',
  curveChartDesc: 'Shows how fast the camera moves for light and strong puck deflections.',
  globalSpeed: 'Overall Speed',
  globalSpeedHelp:
    'Master speed multiplier for all axes. Increase if the camera feels slow, or lower for finer precision.',
  deadzone: 'Deadzone',
  deadzoneHelp:
    'Small center zone that is ignored to prevent unintended drift while your hand rests on the puck.',
  curveLinear: 'Linear',
  curveSmooth: 'Smooth Start',
  curveCustom: 'Custom',
  curveTypeHelp:
    'Linear — speed grows uniformly.\nSmooth Start — slow and precise near center, accelerating smoothly on stronger tilts.\nCustom — place control points on the chart to shape the curve.',
  accelSmoothness: 'Curve Smoothness',
  accelSmoothnessHelp:
    'Shapes the curve on the left:\n• 1.0 — linear (no acceleration);\n• 1.5–2.5 — fine precision near center and fast ramp at full tilt;\n• below 1.0 — fast response from the slightest touch.',
  customPointsCount: 'Points: {n} / 8',
  customPointsHint: 'Click to add · Drag to move · Right-click to remove',
  lockRotationHelp: 'Disables camera rotation — puck will only pan and zoom.',
  lockTranslationHelp: 'Disables panning and zooming — puck will only rotate.',
  dominantAxisHelp:
    'Moves only along the strongest deflected axis — handy for clean straight pans without accidental tilt.',
  perAxisTitle: 'Per-Axis Sensitivity & Inversion',
  perAxisHelp:
    'Fine-tune speed for each motion independently. Check Invert to reverse that axis direction.',
  invert: 'Invert',

  // IntegrationsView
  intTitle: '3D App Integrations',
  intSubtitle: 'Connect SpaceMouse directly to 3D applications without installing 3DxWare',
  rescan: 'Rescan',
  intInstalled: 'Installed',
  intNotInstalled: 'Not installed',
  intNotFound: 'Not found',
  intArtifactMissing: 'Plugin missing',
  intInstalling: 'Installing...',
  intUpdate: 'Update',
  intInstall: 'Install',
  godotProject: 'Godot Project',
  intBlenderInstalled: 'Addon installed in Blender',
  intBlenderReady: 'Ready to install addon',
  intGodotNone: 'No Godot projects found',
  intGodotFound: 'Projects found: {n}',
  intBridgeInstalled: 'WturVal bridge installed in app folder',
  intBridgeReady: 'Ready to install (may require administrator rights)',
  intPlasticityMissing: 'Folder C:\\Program Files\\Plasticity\\app-* not found',
  intNomadMissing: 'Folder C:\\Program Files\\Nomad Sculpt not found',

  // DiagnosticsView
  diagTitle: 'Live Diagnostics',
  diagSubtitle: 'Current service, mouse, and sensor telemetry',
  diagDaemonDownTitle: 'Daemon is not running',
  diagDaemonDownDesc:
    'Start the daemon to monitor mouse status, active window, and live axes. Editing and saving settings works without it.',
  diagDeviceSection: 'Device & Profile Status',
  diagUsbHid: 'USB HID (MI_01)',
  diagLcd: 'LCD Screen (MI_00)',
  diagConnected: 'Connected',
  diagDisconnected: 'Disconnected',
  diagActiveProcess: 'Active Process',
  diagProfileLayer: 'Profile / Layer',
  diagHidGap: 'HID Interval',
  diagHidGapHelp: 'Average interval between sensor packets while moving the puck (~16 ms normally).',
  diagHidPeak: 'HID Peak (3s)',
  diagHidPeakHelp: 'Maximum gap between sensor packets over the last 3 seconds (normally under 25 ms).',
  diagBurstFifo: 'Burst FIFO (3s)',
  diagBurstFifoHelp: 'Peak packets queued in USB at once (normally 1–2 packets).',
  diagLcdBulk: 'LCD USB Bulk',
  diagLcdBulkHelp: 'Transfer duration and compressed size of the last frame sent to the LCD.',
  diagMsUnit: '{v} ms',
  diagPktUnit: '{n} pkt',
  diagKbUnit: '{v} KB',
  diagModeBadge: 'Mode: {phase}',
  diagPhaseActive: 'Active',
  diagPhaseSleep: 'Sleep',
  diagPhaseScreensaver: 'Screensaver',
  diagAxesSection: '6DoF Axis Deflection',
  diagPressedTitle: 'Pressed Buttons',
  diagPressedActive: '{n} active',
  diagPressedEmpty: 'Press any button on SpaceMouse to test.',
  diagConfigPath: 'Config:',
};

const STORAGE_KEY = 'wturval_lang';

function readInitialLang(): Lang {
  if (typeof window !== 'undefined') {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      if (saved === 'en' || saved === 'ru') return saved;
    } catch {
      // ignore storage errors
    }
  }
  return 'ru';
}

class I18nStore {
  lang = $state<Lang>(readInitialLang());

  setLang(next: Lang): void {
    this.lang = next;
    if (typeof window !== 'undefined') {
      try {
        window.localStorage.setItem(STORAGE_KEY, next);
      } catch {
        // ignore storage errors
      }
      document.documentElement.lang = next;
    }
  }

  t(key: MessageKey, params?: Record<string, string | number>): string {
    const dict = this.lang === 'en' ? EN : RU;
    let text = dict[key] ?? RU[key];
    if (params) {
      for (const [k, v] of Object.entries(params)) {
        text = text.replaceAll(`{${k}}`, String(v));
      }
    }
    return text;
  }
}

export const i18n = new I18nStore();

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  return i18n.t(key, params);
}
