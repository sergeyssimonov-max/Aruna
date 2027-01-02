import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { tick } from 'svelte'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import App from './App.svelte'
import { WindowState } from './window-state.svelte'
import { windowActions } from './window-ipc'
import { STATS_SAMPLE } from './stats'
import type {
  BuildFailure_Serialize as BuildFailure,
  BuildProgress_Serialize as BuildProgress,
  BuildReport,
  CorpusOverview_Serialize as CorpusOverview,
  CorpusStats_Serialize as CorpusStats,
  XmlSummary,
} from './bindings'

type ReaderResult<T> = { status: 'ok'; data: T } | { status: 'error'; error: string }

/**
 * Мост в Tauri – один модуль, и заглушка тоже одна.
 *
 * `bindings.ts` порожден tauri-specta и с этого дня единственная поверхность
 * Tauri, которую окно трогает напрямую: подменять `@tauri-apps/api/core` и
 * `@tauri-apps/api/event` порознь значило бы описывать в тесте еще и рантайм
 * specta – два тегированных исхода, `makeEvent` и приведение полезной нагрузки,
 * – ничего из чего окно не выбирает.
 *
 * Отдельно остается один плагин – `dialog`: его окно зовет само, минуя
 * `bindings.ts`, и в этом весь смысл его подмены – проверить, что зовет именно
 * его. До 07.09.2026 заглушка `opener` скрывала ограничения путей `openPath`
 * и все 88 тестов проходили даже при отказе открыть опись. Теперь опись
 * открывают вручную, а кнопка «Запустить» вызывает `launchReader`.
 *
 * `vi.hoisted` здесь не украшение: фабрику `vi.mock` поднимают выше импортов, и
 * обычная переменная в этот момент еще не создана.
 */
const {
  readerWindow,
  launchReader,
  corpusTree,
  corpusLocation,
  corpusOverview,
  overviewEdition,
  corpusUpdate,
  buildUpdate,
  overviewStats,
  overviewXml,
  buildCorpus,
  cancelBuild,
  listen,
  unlisten,
  open,
  startupFontCheckFailed,
} = vi.hoisted(() => ({
  corpusLocation: vi.fn(),
  readerWindow: vi.fn(),
  launchReader: vi.fn(),
  corpusTree: vi.fn(),
  corpusOverview: vi.fn<(path: string) => Promise<ReaderResult<CorpusOverview>>>(),
  startupFontCheckFailed: vi.fn(),
  overviewEdition: vi.fn<(path: string) => Promise<ReaderResult<string | null>>>(),
  corpusUpdate: vi.fn(),
  buildUpdate: vi.fn(),
  overviewStats: vi.fn<(path: string) => Promise<ReaderResult<CorpusStats>>>(),
  overviewXml: vi.fn<(path: string) => Promise<ReaderResult<XmlSummary>>>(),
  buildCorpus: vi.fn(),
  cancelBuild: vi.fn(),
  listen: vi.fn(),
  unlisten: vi.fn(),
  open: vi.fn(),
}))

vi.mock('./bindings', () => ({
  commands: {
    readerWindow,
    launchReader,
    corpusTree,
    startupFontCheckFailed,
    corpusOverview,
    corpusUpdate,
    buildUpdate,
    corpusLocation,
    buildCorpus,
    cancelBuild,
  },
  events: { buildProgress: { listen }, readerAction: { listen: () => Promise.resolve(() => {}) } },
}))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open }))

const DOWNLOADS = '/Users/reader/Downloads'
const PACKAGE = `${DOWNLOADS}/TLHdig_Beta_0.3`
const INVENTORY = `${PACKAGE}/TLHdig_Beta_0.3.html`
const FOLDER = '/Users/reader/Документов/Корпус'

/** Событие прогресса, отправленное с той стороны провода. */
let emit: (payload: BuildProgress) => void = () => {
  throw new Error('окно не подписалось на прогресс')
}

function ok<T>(data: T): { status: 'ok'; data: T } {
  return { status: 'ok', data }
}

function bad<E>(error: E): { status: 'error'; error: E } {
  return { status: 'error', error }
}

function location(present: boolean) {
  return ok({
    downloads: DOWNLOADS,
    package: PACKAGE,
    inventory: INVENTORY,
    package_exists: present,
    inventory_exists: present,
  })
}

/**
 * Ответ `corpus_stats` без разбивки и без счетчиков письма.
 *
 * Такой ответ бывает на самом деле – его дает пакет, у которого нет манифеста,
 * – и проверки о двух итогах пользуются им нарочно: они про две метрики, и
 * лишние строки на экране им только мешали бы. Числа при этом настоящие: они
 * взяты у `STATS_SAMPLE`, а не написаны здесь заново.
 */
const bare: CorpusStats = {
  ...STATS_SAMPLE.manifest,
  spread: { largest: null, singletons: 0, without_cth: 0 },
  fonts: null,
}

/** Прогресс: все поля пусты, кроме названных. */
function tock(over: Partial<BuildProgress> = {}): BuildProgress {
  return {
    job: 7,
    stage: 'writing',
    done: null,
    total: null,
    built: null,
    manuscripts: null,
    groups: null,
    note: null,
    ...over,
  }
}

function report(over: Partial<BuildReport> = {}): BuildReport {
  return {
    job: 7,
    package: PACKAGE,
    inventory: INVENTORY,
    documents: 23936,
    groups: 663,
    disambiguated: 0,
    stylesheet_dropped: 0,
    warnings: [],
    pdfs: { built: 23936, refused: 0 },
    ...over,
  }
}

function failure(over: Partial<BuildFailure> = {}): BuildFailure {
  return {
    code: 'network',
    phase: 'obtaining',
    // Фраза ядра, как она приходит на самом деле: английская.
    message: 'network error while downloading the archive',
    retryable: true,
    cancelled: false,
    ...over,
  }
}

/**
 * Отмена в той форме, в какой ее выдает провод: `cancelled` и **не**
 * `retryable`.
 *
 * Ядро метит любую отмену `retryable: false` (`cli/src/app.rs`), и держит это
 * `a_failure_crosses_with_its_kind_and_its_advice` в `src-tauri`. Умолчание
 * фикстуры – `retryable: true`, поэтому отмена, собранная из нее вручную,
 * порождала форму, которой провод не выдает: проверки отмены смотрели на ветку
 * повторимого отказа, а человек видел другую.
 */
function cancellation(over: Partial<BuildFailure> = {}): BuildFailure {
  return failure({
    code: 'cancelled',
    retryable: false,
    cancelled: true,
    // Фраза ядра дословно: она английская, и окно ее не показывает.
    message: 'cancelled during obtaining',
    ...over,
  })
}

/** Обещание, которое исполняет тест: сборка длится столько, сколько нужно. */
function deferred<T>(): { promise: Promise<T>; settle: (value: T) => void } {
  let settle!: (value: T) => void
  const promise = new Promise<T>((resolve) => {
    settle = resolve
  })
  return { promise, settle }
}

/** Сводка о разметке, какой ее отдает манифест собранного пакета. */
const markup: XmlSummary = {
  documents: 23936,
  read: 23730,
  unread: 206,
  reasons: [
    { reason: 'unterminated-start-tag', documents: 95 },
    { reason: 'element-never-closed', documents: 33 },
    // Причина с нулем приходит с провода и обязана не попасть на экран:
    // строка «0 документов» читается как найденная беда, а не как ее
    // отсутствие.
    { reason: 'unclassified', documents: 0 },
  ],
  documents_not_well_formed: [
    { file: 'CTH 341/KBo 22.91.xml', reason: 'element-never-closed', line: 12, column: 7 },
    { file: 'CTH 448/KBo 15.15.xml', reason: 'crossing-elements', line: 3, column: 40 },
  ],
  // Вторая половина того же вопроса, с 10.09.2026: документы, которые
  // программа читает, а стандарты их не допускают – четыре нарушают XML,
  // тринадцать нарушают пространства имен, оставаясь корректным XML.
  beyond_this_parser: 17,
  limits: [
    { limit: 'raw-less-than-in-attribute-value', documents: 4 },
    { limit: 'colon-without-local-name', documents: 13 },
  ],
  documents_beyond_this_parser: [
    {
      file: 'CTH 211/DAAM 6.93.xml',
      limit: 'raw-less-than-in-attribute-value',
      line: 8,
      column: 47,
    },
  ],
  not_well_formed_xml: 210,
  objected_to: 223,
}

/** Тот же пакет, но собранный до 10.09.2026: второй половины манифест не несет. */
const markupWithoutLimits: XmlSummary = {
  ...markup,
  beyond_this_parser: 0,
  limits: [],
  documents_beyond_this_parser: [],
  not_well_formed_xml: 0,
  objected_to: 0,
}

it('окно пересборки читает выбор читалки и реагирует на его изменение до закрытия', async () => {
  const root = document.documentElement
  const key = 'aruna.theme'
  try {
    localStorage.setItem(key, 'dark')
    const builder = await overPackage()
    expect(root.dataset.theme).toBe('dark')
    expect(builder.querySelector('[role=radiogroup]')).toBeNull()
    localStorage.setItem(key, 'light')
    window.dispatchEvent(new StorageEvent('storage', { key, newValue: 'light' }))
    expect(root.dataset.theme).toBe('light')
    localStorage.removeItem(key)
    window.dispatchEvent(new StorageEvent('storage', { key }))
    expect(root.dataset.theme).toBeUndefined()
    cleanup()
    localStorage.setItem(key, 'dark')
    window.dispatchEvent(new StorageEvent('storage', { key, newValue: 'dark' }))
    expect(root.dataset.theme).toBeUndefined()
  } finally {
    localStorage.removeItem(key)
  }
})

/** Окно пересборки над готовым пакетом. */
async function overPackage(
  stats: CorpusStats = bare,
  xml: XmlSummary | null = markup,
): Promise<HTMLElement> {
  corpusLocation.mockResolvedValue(location(true))
  overviewStats.mockResolvedValue(ok(stats))
  overviewXml.mockResolvedValue(
    xml === null ? bad('манифест пакета не содержит сведений о разметке') : ok(xml),
  )
  const { container } = render(App, { mode: 'rebuild' })
  await screen.findByRole('button', { name: 'Запустить' })
  return container
}

/**
 * Пояснения о разметке одной строкой.
 *
 * Абзацев с 13.09.2026 два – о последствии и о том, что говорят стандарты, – и
 * проверка, читающая только первый, молча перестала бы видеть второй.
 */
function aboutText(container: HTMLElement): string {
  return Array.from(container.querySelectorAll('.markup-about'))
    .map((node) => node.textContent ?? '')
    .join(' ')
    .replace(/\s+/g, ' ')
}

/** Окно, открытое там, где пакета нет. */
async function overNothing(): Promise<HTMLElement> {
  corpusLocation.mockResolvedValue(location(false))
  const { container } = render(App)
  await screen.findByRole('button', { name: 'Собрать по умолчанию' })
  return container
}

/** Подписи всех кнопок окна, в порядке разметки. */
function buttons(): string[] {
  return screen.getAllByRole('button').map((button) => button.textContent?.trim() ?? '')
}

/** Нажать главную кнопку – ту, на которой держится сценарий E2E. */
async function primary(): Promise<HTMLElement> {
  return await screen.findByTestId('primary')
}

beforeEach(() => {
  readerWindow.mockResolvedValue(ok(null))
  launchReader.mockResolvedValue(ok(null))
  startupFontCheckFailed.mockResolvedValue(false)
  vi.clearAllMocks()
  overviewEdition.mockReset().mockResolvedValue(ok(null))
  corpusUpdate.mockReset().mockResolvedValue(ok(false))
  // Let tests vary one section of the combined reply at a time.
  corpusOverview.mockReset().mockImplementation(async (path: string) => {
    const [stats, xml, edition] = await Promise.allSettled([
      overviewStats(path),
      overviewXml(path),
      overviewEdition(path),
    ])
    const counted =
      stats.status === 'fulfilled' ? stats.value : bad('Не удалось прочитать статистику.')
    return ok({
      stats: counted.status === 'ok' ? counted : { status: 'error', data: counted.error },
      xml: xml.status === 'fulfilled' && xml.value.status === 'ok' ? xml.value.data : null,
      edition:
        edition.status === 'fulfilled' && edition.value.status === 'ok' ? edition.value.data : null,
    })
  })
  listen.mockImplementation((callback: (event: { payload: BuildProgress }) => void) => {
    emit = (payload: BuildProgress) => {
      callback({ payload })
    }
    return Promise.resolve(unlisten)
  })
  cancelBuild.mockResolvedValue(undefined)
})

afterEach(cleanup)

describe('проверка шрифтов при запуске', () => {
  it('показывает предупреждение до начала сборки', async () => {
    startupFontCheckFailed.mockResolvedValue(true)
    corpusLocation.mockResolvedValue(location(false))
    render(App)

    expect(await screen.findByText(/Не удалось проверить шрифты для PDF/)).toHaveTextContent(
      'Переустановите Aruna из установочного образа.',
    )
    expect(buildCorpus).not.toHaveBeenCalled()
  })

  it('сохраняет доступ к читалке при предупреждении о шрифтах', async () => {
    startupFontCheckFailed.mockResolvedValue(true)
    await overPackage()
    expect(screen.getByText(/Не удалось проверить шрифты для PDF/)).toBeInTheDocument()
    await fireEvent.click(await primary())
    await vi.waitFor(() => expect(launchReader).toHaveBeenCalledWith(PACKAGE))
  })

  it('при исправных шрифтах не показывает предупреждение', async () => {
    await overPackage()

    expect(screen.queryByText(/Не удалось проверить шрифты для PDF/)).toBeNull()
  })
})

describe('пакет есть', () => {
  /**
   * **Оба числа на экране, и оба – из ответа команды.**
   *
   * Числа взяты настоящие, из манифеста текущего пакета, и разряды проверяются
   * вместе с ними: разделитель – неразрывный пробел, поставленный самим окном,
   * а не разрядка, которую подставит чужая локаль.
   */
  it('показывает рукописи и группы из corpus_stats', async () => {
    const container = await overPackage()

    expect(screen.getByText(/Рукописей/)).toBeInTheDocument()
    expect(screen.getByText(/Групп CTH/)).toBeInTheDocument()

    // Прямо по узлам, а не через `getByText`: тот приводит пробелы к обычным
    // перед сравнением, и неразрывный разделитель – единственное, что здесь
    // легко потерять молча, – проверять было бы нечем.
    // Блок разметки исключен: с 06.09 у него свои счетчики, а этот тест про
    // два числа заголовка. Селектор без оговорки собрал бы все подряд и
    // ломался бы от любой новой строки на экране.
    const counts = Array.from(container.querySelectorAll('.count'))
      .filter((node) => !node.closest('.markup'))
      .map((node) => node.textContent)
    expect(counts).toEqual(['23 936', '663'])
  })

  /**
   * **Путь окно не сочиняет.**
   *
   * `corpus_stats` получает ровно то, что вернул `corpus_location`. Вторая
   * догадка о том, где лежит пакет, разошлась бы с первой при первой же правке
   * ядра – проверка держит их одной.
   */
  it('передает в corpus_stats путь, названный corpus_location', async () => {
    await overPackage()
    expect(corpusOverview).toHaveBeenCalledExactlyOnceWith(PACKAGE)
  })

  /**
   * **Разбивка встает отдельной строкой.**
   *
   * Числа – настоящие, из манифеста текущего пакета: в самой большой группе
   * CTH 832 четыре с половиной тысячи фрагментов, а 116 групп состоят из
   * одного. Ради этой несоразмерности разбивка и заведена – два итога о ней
   * не говорят ничего.
   */
  it('показывает разбивку по CTH', async () => {
    const container = await overPackage(STATS_SAMPLE.manifest)

    await screen.findByText(/Самая большая группа/)
    const rows = Array.from(container.querySelectorAll('.spread'))
      .filter((node) => !node.closest('.markup'))
      .map((node) => node.textContent?.replace(/\s+/g, ' ').trim())

    expect(rows).toEqual(['Самая большая группа – CTH 832 (4 480) Групп из одной рукописи – 116'])
  })

  /**
   * **На экране пакета ровно пять чисел, и это решение, а не то, что вышло.**
   *
   * 06.09.2026 их было тринадцать: к пяти тогдашним прибавлялись рукописи без
   * CTH, четыре счетчика письма, разбивка по причинам и список из двухсот
   * имен под раскрытием. Каждое из них было верным и ни одно не было нужным
   * в первую секунду: экран отвечает на вопрос «что получилось», а не заменяет
   * собой манифест, где все это лежит по-прежнему.
   *
   * Шестым с 10.09.2026 стояло 223, и 13.09.2026 оно с экрана снято. Не потому,
   * что чисел стало много, а потому, что подпись под ним была неверна: она
   * называла 206 «некорректными XML», а 223 – счетом «полностью строгого
   * разбора», то есть три разных вопроса выстраивала в одну шкалу строгости,
   * которой нет. Крупным осталось одно число – непрочитанные, у которого
   * единственного есть последствие для человека; 210 и 13 ушли в пояснение
   * обычным текстом, как число 17 стояло там и раньше. Шестое возвращается
   * только вместе с вопросом, на который оно отвечает, а не как счетчик.
   *
   * Пятое число с 13.09.2026 – 223, а не 206. Последствие «не будут
   * преобразованы» принадлежит множеству, которое отвергает модель документа,
   * а 206 – только отказы разборщика: подпись обещала читателю последствие
   * чужого числа.
   *
   * Тест перечисляет строки целиком, а не ищет пропавшее по одному: список
   * того, чего нет, растет с каждым снятым счетчиком и ничего не говорит о
   * том, что осталось. Про счетчики письма он заодно и есть последняя
   * проверка – они с экрана сняты, а с провода нет.
   */
  it('показывает ровно пять чисел и ничего больше', async () => {
    const container = await overPackage(STATS_SAMPLE.manifest)
    await screen.findByText(/Самая большая группа/)

    const plain = (node: Element) => node.textContent?.replace(/\s+/g, ' ').trim()

    expect(Array.from(container.querySelectorAll('.count')).map(plain)).toEqual([
      '23 936',
      '663',
      'CTH 832',
      '116',
      '223',
    ])
    expect(Array.from(container.querySelectorAll('.metrics, .spread')).map(plain)).toEqual([
      'Рукописей – 23 936 Групп CTH – 663',
      'Самая большая группа – CTH 832 (4 480) Групп из одной рукописи – 116',
      'Не могут быть преобразованы в PDF – 223 из 23 936',
    ])
  })

  /**
   * **Отказ команды не уносит с собой окно.**
   *
   * Текст отказа встает под заголовком, заголовок и кнопки остаются: окно
   * сообщает, что смогло, а не заменяется сообщением об ошибке целиком. Отказ
   * приходит тегированным исходом, а не брошенным исключением, – так его и
   * присылает `bindings.ts`.
   */
  it('на отказе команды показывает текст ошибки, сохраняя заголовок и кнопки', async () => {
    corpusLocation.mockResolvedValue(location(true))
    overviewStats.mockResolvedValue(bad('пакет по этому пути не найден'))

    render(App)

    expect(await screen.findByText('пакет по этому пути не найден')).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toBeInTheDocument()
    expect(await primary()).toHaveTextContent('Собрать')
    expect(screen.queryByText(/Рукописей/)).toBeNull()
  })

  /**
   * **Сводка о разметке видна, и видно, что документы никуда не делись.**
   *
   * Числа – это половина дела. Вторая половина в том, что читатель не должен
   * уйти с мыслью, будто 223 документа из пакета выброшены: они там, и экран
   * обязан сказать это словами, а не умолчанием.
   *
   * Фраза снималась на несколько часов 06.09.2026, когда экран сводили к пяти
   * числам, и возвращена решением владельца в тот же день. Это единственная
   * строка на экране, которая не число, и держать ее тестом стоит именно
   * поэтому: снять ее легко и незаметно, а без нее `223` читается как
   * «223 выброшено».
   */
  it('показывает, сколько документов не будут преобразованы, и что они в пакете', async () => {
    await overPackage()

    expect(corpusOverview).toHaveBeenCalledWith(PACKAGE)
    expect(await screen.findByText(/Не могут быть преобразованы/)).toBeInTheDocument()
    expect(screen.getByText('223')).toBeInTheDocument()
    // Не только числа: экран обязан сказать словами, что документы на месте.
    expect(
      screen.getByText(/все эти рукописи сохранены в библиотеке в формате XML/i),
    ).toBeInTheDocument()
    // Ни одного слова, приписывающего документу то, чего с ним не делали.
    // Список русский с 06.09.2026, вместе с самим экраном: английские слова
    // после перевода не встретились бы никогда и проверку обессмыслили бы.
    // Основы, а не формы, и «некорректный» в список не входит – так эти
    // документы называет спецификация.
    const shown = (document.body.textContent ?? '').toLowerCase()
    for (const word of ['отклон', 'отверг', 'исключ', 'испорч', 'поврежд', 'сломан', 'ошибк']) {
      expect(shown).not.toContain(word)
    }
  })

  /**
   * **Экран объясняет, в чем беда, а не только сколько ее.**
   *
   * Числа без объяснения читаются как приговор пакету. Пояснение обязано
   * сказать две вещи: беда в разметке исходных документов и документы на
   * месте. Проверяется по смыслу – по оборотам, которые нельзя убрать, не убрав
   * саму мысль.
   *
   * До 17.09.2026 пояснение говорило и третье: из чего складывается 223 – три
   * составляющие, каждая со своим вопросом, – и где лежит поименный список.
   * Решением владельца это с экрана снято; разбор лежит в манифесте, и экран
   * отвечает на вопрос «что получилось», а не «из чего это сложилось».
   */
  it('объясняет, что за документы', async () => {
    const container = await overPackage()
    await screen.findByText(/Не могут быть преобразованы/)

    const about = aboutText(container)

    expect(about).toContain('Причина – особенности исходной разметки.')
    expect(about).toContain('Все эти рукописи сохранены в библиотеке в формате XML.')
    // Составляющих на экране нет – ни списка, ни его чисел, ни отсылки к
    // манифесту, которая была при них.
    expect(container.querySelectorAll('.markup-parts')).toHaveLength(0)
    expect(about).not.toContain('206')
    expect(about).not.toContain('manifest.json')
    // 210 – ответ на вопрос о стандарте XML, а не часть 223: на экране его нет.
    expect(about).not.toContain('210')
  })

  /**
   * **Словарь разработчика с экрана ушел.**
   *
   * «Строгий разбор» человеку говорит, будто есть настройка, которую можно
   * подкрутить, а словом «некорректный» нельзя называть 223: тринадцать из них
   * законны по XML 1.0 и нарушают «Пространства имен в XML», отдельный
   * стандарт. Так говорят манифест и `docs/XML-CONTRACT.md`, и сказать на
   * экране иначе значило бы противоречить собственному пакету.
   *
   * Прежде тест держал и вторую половину – фразу «13 корректны как XML» в
   * пояснении. Составляющие сняты с экрана 17.09.2026 решением владельца, и
   * фраза ушла вместе с ними: экран больше не говорит об этих тринадцати
   * ничего, ни хорошего, ни дурного.
   */
  it('не говорит о строгости и не называет документы некорректными', async () => {
    await overPackage()
    await screen.findByText(/Не могут быть преобразованы/)

    const shown = (document.body.textContent ?? '').toLowerCase()
    for (const word of ['строг', 'некорректн']) {
      expect(shown).not.toContain(word)
    }
  })

  /**
   * **Пакет, собранный между 06.09 и 10.09.2026, последствия не заявляет.**
   *
   * Манифест такого пакета числа модели не несет – только отказы разборщика.
   * Поставить под ними «не будут преобразованы» значило бы повторить ту же
   * ошибку привязки: модель отвергает больше, а сколько – этот пакет не знает.
   * Поэтому 206 стоит под своим собственным вопросом, без PDF, и составляющих
   * нет: «еще 0 документов» сказало бы о корпусе неправду.
   *
   * Отсылка к `manifest.json` снята отсюда 18.09.2026 решением владельца – тем
   * же, каким она ушла из главной ветки сутками раньше. Цена названа: читатель
   * пакета, собранного между 06.09 и 10.09.2026, ниоткуда на экране не узнает,
   * что поименный список с причинами и номерами строк лежит в манифесте. Сам
   * список не тронут, и экран нигде больше манифеста не называет.
   */
  it('без числа модели показывает непрочитанные под их вопросом', async () => {
    const container = await overPackage(bare, markupWithoutLimits)
    await screen.findByText(/Программа не прочитала/)

    const row = container.querySelector('.markup .spread')?.textContent?.replace(/\s+/g, ' ').trim()
    expect(row).toBe('Программа не прочитала – 206 из 23 936')
    expect(screen.queryByText(/Не могут быть преобразованы/)).toBeNull()

    const about = aboutText(container)
    expect(about).toContain('Исходные файлы сохранены в библиотеке.')
    expect(about).not.toContain('PDF')
    expect(about).not.toContain('пространств имен')
    expect(about).not.toContain('manifest.json')
    expect(container.querySelectorAll('.markup-about')).toHaveLength(1)
  })

  /**
   * **Крупное число – число модели, а не разборщика.**
   *
   * Числа нарочно не настоящие и не связаны суммой: окно, взявшее крупным
   * `unread` или сложившее составляющие само, покажет здесь не то. До
   * 13.09.2026 оно так и делало – показывало 206 с последствием, которое
   * принадлежит 223.
   */
  it('ставит крупным то, что отвергает модель', async () => {
    const container = await overPackage(bare, { ...markup, unread: 5, objected_to: 40 })
    await screen.findByText(/Не могут быть преобразованы/)

    const big = Array.from(container.querySelectorAll('.markup .count')).map((node) =>
      node.textContent?.trim(),
    )
    expect(big).toEqual(['40'])
  })

  /**
   * **Пакет, собранный до 06.09.2026, открывается как обычно.**
   *
   * Его манифест сведений о разметке не несет, и это не поломка окна. Отказ
   * `corpus_xml` не имеет права увести экран в `unreadable`: числа рукописей
   * на месте, опись открывается, отсутствует только один раздел.
   */
  it('без сведений о разметке в манифесте показывает пакет как обычно', async () => {
    await overPackage(bare, null)

    expect(await primary()).toHaveTextContent('Запустить')
    expect(screen.queryByText(/Не могут быть преобразованы/)).toBeNull()
  })

  it('запускает читалку для готовой библиотеки без HTML-описи', async () => {
    corpusLocation.mockResolvedValue(
      ok({
        downloads: DOWNLOADS,
        package: PACKAGE,
        inventory: INVENTORY,
        package_exists: true,
        inventory_exists: false,
      }),
    )
    render(App, { mode: 'rebuild' })
    expect(await primary()).toHaveTextContent('Запустить')
    await fireEvent.click(await primary())
    await vi.waitFor(() => expect(launchReader).toHaveBeenCalledWith(PACKAGE))
  })
})

describe('ничего не собрано', () => {
  /**
   * **Пакета нет – окно и не спрашивает о нем чисел.**
   *
   * `corpus_stats` по несуществующему пути отказал бы, и окно показало бы
   * отказ там, где на самом деле все в порядке: собирать еще не начинали.
   * Заголовок говорит именно это, а главная кнопка предлагает начать.
   */
  it('зовет собрать и не спрашивает чисел', async () => {
    await overNothing()

    expect(corpusOverview).not.toHaveBeenCalled()
    expect(screen.queryByRole('radiogroup', { name: 'Тема оформления' })).not.toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(/здесь еще нет/)
    expect(await primary()).toHaveTextContent('Собрать по умолчанию')
    expect(screen.getByRole('button', { name: 'Собрать в папку…' })).toBeInTheDocument()
  })

  /** **Время сборки названо одно** – сборка всегда с PDF. */
  it('говорит, сколько занимает сборка', async () => {
    const container = await overNothing()

    const about = container.querySelector('.about')?.textContent?.replace(/\s+/g, ' ')
    expect(about).toContain('Сборка обычно занимает несколько минут.')
    expect(about).not.toContain('с небольшим')
  })

  /**
   * **Взять архив с диска окно не предлагает нигде.**
   *
   * Источник один – портал, решением владельца 06.09.2026. Держит это форма
   * команды: единственный ее аргумент – папка назначения, назвать архив
   * нечем. Проверка стоит на том, что видит человек: кнопка, которая
   * вернулась бы вместе с выбором.
   */
  it('нигде не предлагает взять архив с диска', async () => {
    await overNothing()

    expect(screen.queryByRole('button', { name: /архив/i })).toBeNull()
  })

  /**
   * **Папка выбирается, и выбранная уходит в команду.**
   *
   * Каталог, а не файл, и один: `build_corpus` проверяет путь у себя, но
   * предлагать выбрать три папки сразу окно не должно. Источник при этом не
   * трогается – аргумента, которым его можно назвать, у команды нет.
   */
  it('отдает выбранную папку в build_corpus', async () => {
    open.mockResolvedValue(FOLDER)
    buildCorpus.mockReturnValue(deferred<unknown>().promise)
    await overNothing()

    await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))

    expect(open).toHaveBeenCalledWith({ multiple: false, directory: true })
    await vi.waitFor(() => expect(buildCorpus).toHaveBeenCalledWith(FOLDER))
  })

  /** **Закрытый без выбора диалог – не событие: окно остается как было.** */
  it('на отмененном выборе папки ничего не делает', async () => {
    open.mockResolvedValue(null)
    await overNothing()

    await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))

    await vi.waitFor(() => expect(open).toHaveBeenCalled())
    expect(buildCorpus).not.toHaveBeenCalled()
    expect(await primary()).toHaveTextContent('Собрать по умолчанию')
  })

  /**
   * **До главной кнопки доходит первая же табуляция, и с клавиатуры она
   * работает.**
   *
   * Главное действие стоит в ряду первым – это и проверяется: `click()` в
   * остальных проверках зовет обработчик, минуя фокус и клавиатуру, поэтому об
   * их работе он не говорит ничего. §4 контракта числит доступ с клавиатуры
   * среди того, что фронтенд обязан проверять.
   */
  it('дает нажать главную кнопку с клавиатуры', async () => {
    const user = userEvent.setup()
    buildCorpus.mockReturnValue(deferred<unknown>().promise)
    await overNothing()

    await user.tab()
    expect(await primary()).toHaveFocus()

    await user.keyboard('{Enter}')

    expect(buildCorpus).toHaveBeenCalledWith(null)
  })
})

describe('идет сборка', () => {
  /** Запустить сборку и остановить окно на ней. */
  async function building(): Promise<{
    container: HTMLElement
    finish: (value: unknown) => void
  }> {
    const run = deferred<unknown>()
    buildCorpus.mockReturnValue(run.promise)
    const container = await overNothing()
    await fireEvent.click(await primary())
    await screen.findByRole('button', { name: 'Отменить' })
    return { container, finish: run.settle }
  }

  /**
   * **Пока сборка идет, окно занято ею.**
   *
   * Стадия названа по-русски, главная кнопка сменилась на отмену, и числа
   * прошлого экрана не остались: они были о другом пакете.
   */
  it('показывает стадию и предлагает отменить', async () => {
    await building()

    emit(tock({ stage: 'parsing' }))
    await tick()

    expect(screen.getByText('Разбираю архив')).toBeInTheDocument()
    expect(await primary()).toHaveTextContent('Отменить')
  })

  /**
   * **Полоса – это доля, а доля бывает не всегда.**
   *
   * Знаменатель объявляет стадия, тик заполняет числитель. Пока обеих половин
   * нет, полоса движется без деления, и `aria-valuenow` у нее отсутствует: по
   * ARIA это и означает «идет, но неизвестно сколько». Загрузка, чью длину
   * сервер не назвал, – ровно этот случай, и он настоящий.
   */
  it('двигает полосу по событию прогресса', async () => {
    const { container } = await building()

    emit(tock({ stage: 'downloading', done: 512 }))
    await tick()
    expect(screen.getByRole('progressbar')).not.toHaveAttribute('aria-valuenow')
    expect(container.querySelector('.bar-waiting')).not.toBeNull()

    emit(tock({ stage: 'writing', done: 5984, total: 23936 }))
    await tick()
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '25')
    expect(container.querySelector<HTMLElement>('.bar-fill')?.style.width).toBe('25%')

    emit(tock({ stage: 'writing', done: 23936, total: 23936 }))
    await tick()
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '100')
    expect(container.querySelector<HTMLElement>('.bar-fill')?.style.width).toBe('100%')
  })

  /**
   * **Фаза PDF названа своей стадией, а ее ход – строкой под полосой**
   * (решение владельца 18.10.2026, 4.1).
   *
   * Объявление стадии несет `built: 0`, и строка стоит уже на нем; тики
   * несут числа ядра. Числа – разрядкой, как всюду в окне.
   */
  it('называет фазу PDF и ее ход с построенными', async () => {
    const { container } = await building()
    const line = () => container.querySelector('.metrics')?.textContent?.replace(/\s+/g, ' ').trim()

    emit(tock({ stage: 'writing-pdfs', done: 0, built: 0, total: 23936 }))
    await tick()
    expect(screen.getByText('Перевожу документы в PDF')).toBeInTheDocument()
    expect(line()).toBe('Обработано – 0 из 23 936, PDF построено – 0')

    emit(tock({ stage: 'writing-pdfs', done: 5984, built: 5980, total: 23936 }))
    await tick()
    expect(line()).toBe('Обработано – 5 984 из 23 936, PDF построено – 5 980')
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '25')
  })

  /** Строка хода PDF – только в фазе PDF: у записи документов ее нет. */
  it('не говорит о PDF на записи документов', async () => {
    await building()

    emit(tock({ stage: 'writing', done: 5984, total: 23936 }))
    await tick()
    expect(screen.getByText('Записываю документы')).toBeInTheDocument()
    expect(screen.queryByText(/PDF/)).toBeNull()
  })

  /**
   * **Числа и предложение прогона держатся на экране, а не мигают.**
   *
   * «Нашлось 23 936 документов» сказано один раз, стадией `indexed`, и
   * следующее же событие стерло бы это, хотя оно не перестало быть правдой.
   */
  it('оставляет на экране числа и предложение, названные прошлой стадией', async () => {
    await building()

    emit(tock({ stage: 'zenodo-notice', note: 'запись перенесена' }))
    emit(tock({ stage: 'headers-read', manuscripts: 23936, groups: 663 }))
    emit(tock({ stage: 'writing', done: 1, total: 23936 }))
    await tick()

    expect(screen.getByText('запись перенесена')).toBeInTheDocument()
    expect(screen.getByText(/Рукописей/)).toBeInTheDocument()
    expect(screen.getByText('23 936')).toBeInTheDocument()
    expect(screen.getByText('663')).toBeInTheDocument()
    expect(screen.getByText('Записываю документы')).toBeInTheDocument()
  })

  /**
   * **Чужой прогон на этот экран не попадает.**
   *
   * Свой номер окно узнает от первого дошедшего события – `JobId` выдается в
   * рабочем потоке, и раньше его неоткуда взять, – и все, что придет с другим
   * номером, не о том, что окно показывает.
   */
  it('не пускает на экран событие чужого прогона', async () => {
    await building()

    emit(tock({ job: 7, stage: 'parsing' }))
    await tick()
    emit(tock({ job: 8, stage: 'downloading', done: 1, total: 2 }))
    await tick()

    expect(screen.getByText('Разбираю архив')).toBeInTheDocument()
    expect(screen.queryByText('Скачиваю архив')).toBeNull()
    expect(screen.getByRole('progressbar')).not.toHaveAttribute('aria-valuenow')
  })

  /**
   * **Отмена подтверждается дважды.**
   *
   * Нажатие только говорит, что просьбу услышали: кнопка гаснет и меняет
   * подпись на «Останавливаю…», рядом встает строка о том, что это может
   * занять несколько секунд. «Остановлено» окно скажет отдельно – по отказу с
   * `cancelled`, пришедшему из ядра (§3 контракта).
   */
  /**
   * **Номер прошлого прогона снимается и тогда, когда оборвался мост.**
   *
   * Номер прогона защелкивается первым дошедшим событием, а снимает его только
   * `finished` – номер прогона, чей отчет уже получен. По ветке отказа он
   * ставится, а по ветке оборванного моста не ставился вовсе: опоздавшее
   * событие прошлого прогона защелкивало его номер заново, и все события
   * следующего прогона окно отбрасывало как чужие – полоса стояла на «Начинаю»
   * всю сборку, хотя сборка шла.
   */
  it('не защелкивает номер прошлого прогона, если мост оборвался', async () => {
    const first = deferred<unknown>()
    buildCorpus.mockReturnValue(first.promise)
    await overNothing()
    await fireEvent.click(await primary())
    await screen.findByRole('button', { name: 'Отменить' })

    emit(tock({ job: 7, stage: 'parsing' }))
    await tick()

    first.settle(Promise.reject(new Error('мост оборвался')))
    // Сам текст ошибки моста на экран не идет: у окна на этот случай своя
    // фраза, как и на коды ядра.
    await screen.findByText(/Связь с ядром программы оборвалась/)

    const second = deferred<unknown>()
    buildCorpus.mockReturnValue(second.promise)
    await fireEvent.click(await primary())
    await screen.findByRole('button', { name: 'Отменить' })

    // Опоздавшее событие прошлого прогона – и следом настоящее, свое.
    emit(tock({ job: 7, stage: 'writing' }))
    await tick()
    emit(tock({ job: 8, stage: 'downloading' }))
    await tick()

    expect(screen.getByText('Скачиваю архив')).toBeInTheDocument()
  })

  it('при быстром двойном нажатии запускает одну сборку и принимает ее отчет', async () => {
    const user = userEvent.setup()
    const run = deferred<unknown>()
    corpusLocation.mockResolvedValue(location(false))
    buildCorpus.mockReturnValue(run.promise)
    render(App)
    const start = await screen.findByRole('button', { name: 'Собрать по умолчанию' })
    await user.dblClick(start)
    expect(buildCorpus.mock.calls).toEqual([[null]])
    expect(screen.getByRole('button', { name: 'Отменить' })).toBeEnabled()
    run.settle(ok(report()))
    expect(
      await screen.findByRole('heading', { name: /Библиотека .+ собрана/ }),
    ).toBeInTheDocument()
  })

  it('возвращает кнопку отмены после обрыва IPC и позволяет попросить еще раз', async () => {
    await building()
    cancelBuild.mockRejectedValueOnce(new Error('IPC connection closed'))
    await fireEvent.click(screen.getByRole('button', { name: 'Отменить' }))
    expect(await screen.findByText(/Не удалось передать просьбу об остановке/)).toBeInTheDocument()
    await fireEvent.click(screen.getByRole('button', { name: 'Отменить' }))
    expect(cancelBuild).toHaveBeenCalledTimes(2)
    expect(screen.getByRole('button', { name: 'Останавливаю…' })).toBeDisabled()
  })

  it('пока занята папка, принимает отмену, но не обещает ее после начала публикации', async () => {
    const { finish } = await building()
    emit(tock({ stage: 'waiting-for-publication' }))
    await tick()
    const button = await primary()
    expect(button).toBeEnabled()
    await fireEvent.click(button)
    expect(button).toHaveTextContent('Останавливаю…')

    emit(tock({ stage: 'publishing' }))
    await tick()
    expect(button).toBeDisabled()
    expect(button).toHaveTextContent('Завершаю…')
    expect(screen.getByText('Публикую библиотеку')).toBeInTheDocument()
    expect(screen.getByText(/прерывать ее уже нельзя/)).toBeInTheDocument()
    expect(screen.queryByText(/Остановка может/)).toBeNull()

    emit(tock({ stage: 'checking-published' }))
    emit(tock({ stage: 'writing' }))
    await tick()
    expect(screen.getByText('Проверяю опубликованный пакет')).toBeInTheDocument()
    expect(button).toBeDisabled()
    expect(cancelBuild).toHaveBeenCalledOnce()
    finish(ok(report()))
    expect(
      await screen.findByRole('heading', { name: /Библиотека .+ собрана/ }),
    ).toBeInTheDocument()
    expect(screen.queryByText('Остановлено')).toBeNull()
  })

  it.each(['checking-published', 'previous-package-left'] as const)(
    'закрывает отмену, если первым сообщением о публикации стало %s',
    async (stage) => {
      const state = new WindowState()
      const actions = windowActions(state)
      state.begin(null, null)
      state.advance(tock({ stage: 'publishing-without-lock' }))
      state.advance(tock({ job: 8, stage: 'publishing' }))
      expect(state.screen).toMatchObject({ control: 'running' })
      state.advance(tock({ stage }))
      state.advance(tock({ stage: 'waiting-for-publication' }))
      expect(state.screen).toMatchObject({ control: 'publishing', progress: { stage } })
      await actions.stop()
      expect(cancelBuild).not.toHaveBeenCalled()
      state.finish()
      state.begin(null, null)
      state.advance(tock({ stage: 'publishing' }))
      await actions.stop()
      await actions.stop()
      expect(cancelBuild).toHaveBeenCalledOnce()
    },
  )

  it('отказ запроса остановки прежней сборки не меняет состояние следующей', async () => {
    const state = new WindowState()
    const actions = windowActions(state)
    state.begin(null, null)
    cancelBuild.mockRejectedValueOnce(new Error('IPC connection closed'))
    const stopping = actions.stop()
    state.finish(7)
    state.begin(null, null)
    const next = actions.stop()
    await Promise.all([stopping, next])
    expect(cancelBuild).toHaveBeenCalledTimes(2)
    expect(state.screen).toMatchObject({ kind: 'building', control: 'stopping' })
    expect(state.trouble).toBeNull()
  })

  it('запоздалый отказ отмены не разблокирует публикацию и не предлагает повтор', async () => {
    const state = new WindowState()
    const actions = windowActions(state)
    state.begin(null, null)
    cancelBuild.mockRejectedValueOnce(new Error('IPC connection closed'))
    const stopping = actions.stop()
    state.advance(tock({ stage: 'publishing' }))
    await stopping
    await actions.build(null)
    expect(buildCorpus).not.toHaveBeenCalled()
    expect(state.screen).toMatchObject({ kind: 'building', control: 'publishing' })
    expect(state.trouble).toBeNull()
  })

  it('не предлагает отмену после отчета, пока загружается сводка пакета', async () => {
    const { finish } = await building()
    const summary = deferred<ReaderResult<CorpusOverview>>()
    corpusOverview.mockReturnValueOnce(summary.promise)
    finish(ok(report()))
    expect(await screen.findByText('Готовлю отчет')).toBeInTheDocument()
    expect(await primary()).toBeDisabled()
    summary.settle(bad('Сводка недоступна'))
    expect(await screen.findByRole('button', { name: 'Запустить' })).toBeEnabled()
  })

  it('на отмену говорит «Останавливаю…» и ждет подтверждения', async () => {
    const { finish } = await building()

    await fireEvent.click(await primary())

    expect(cancelBuild).toHaveBeenCalledTimes(1)
    const button = await primary()
    expect(button).toHaveTextContent('Останавливаю…')
    expect(button).toBeDisabled()
    expect(screen.getByText(/может занять несколько секунд/)).toBeInTheDocument()
    // Ядро еще не ответило – значит, «Остановлено» еще не правда.
    expect(screen.queryByText('Остановлено')).toBeNull()

    finish(bad(cancellation()))

    // По имени, а не по уровню: заголовок на экране уже есть, и `findBy` вернул
    // бы прежний, не дожидаясь ответа ядра. Ожидается смена текста, а не
    // появление элемента.
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Остановлено' }),
    ).toBeInTheDocument()
  })

  /**
   * **Остановленная сборка не выдается за готовую.**
   *
   * Шестая красная позиция заслона 13.09.2026 – со стороны окна. Отмена уже
   * проверялась двумя тестами: что нажатие уходит в ядро и что по отказу с
   * `cancelled` заголовок становится «Остановлено». Не проверялось третье, и
   * оно и есть предмет позиции: что после отмены на экране не остается ничего
   * от прогона, которого не было – ни полосы, ни стадии, ни отчета, ни
   * предложения открыть опись, которой никто не писал. Прогон начат из
   * состояния «пакета нет», поэтому пакету взяться неоткуда.
   */
  it('на отмене не оставляет на экране ни полосы, ни отчета, ни описи', async () => {
    const { finish } = await building()

    emit(tock({ stage: 'writing', done: 5984, total: 23936 }))
    await tick()
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '25')

    await fireEvent.click(await primary())
    finish(bad(cancellation()))

    expect(await screen.findByText(/Остановлено во время подготовки архива/)).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Остановлено')
    expect(screen.queryByRole('progressbar')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Запустить' })).toBeNull()
    expect(screen.queryByText(/Документов/)).toBeNull()
  })
})

describe('кончилось', () => {
  it('в новом окне читает пакет из команды запуска без поиска другой библиотеки', async () => {
    const built = FOLDER + '/TLHdig_Beta_0.4'
    render(App, { readerPackage: built })
    await screen.findByRole('radiogroup')
    expect(corpusTree).toHaveBeenCalledExactlyOnceWith(built)
    expect(corpusLocation).not.toHaveBeenCalled()
    expect(readerWindow).not.toHaveBeenCalled()
  })

  it('оставляет отчет до закрытия окна и читает готовую библиотеку при новом запуске', async () => {
    await overNothing()
    buildCorpus.mockResolvedValueOnce(ok(report()))
    await fireEvent.click(await primary())
    await screen.findByText(/^Документов –/)
    expect(readerWindow).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: 'Читать' })).toBeNull()
    cleanup()
    corpusLocation.mockResolvedValue(location(true))
    overviewStats.mockResolvedValue(ok(bare))
    overviewEdition.mockResolvedValue(ok('Beta 0.4'))
    corpusTree.mockResolvedValueOnce(ok([]))
    render(App)
    await screen.findByRole('radiogroup')
    expect(readerWindow).toHaveBeenCalledTimes(1)
    expect(corpusTree).toHaveBeenCalledExactlyOnceWith(PACKAGE)
    expect(corpusUpdate).not.toHaveBeenCalled()
    expect(buildUpdate).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: 'Назад' })).toBeNull()
    await fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.getByRole('radiogroup')).toBeInTheDocument()
  })

  it('не показывает отчет о сборке при увеличении окна для чтения', async () => {
    corpusLocation.mockResolvedValue(location(true))
    overviewStats.mockResolvedValue(ok(bare))
    const pending = deferred<unknown>()
    readerWindow.mockReturnValueOnce(pending.promise)
    corpusTree.mockResolvedValueOnce(ok([]))
    render(App)
    await vi.waitFor(() => expect(readerWindow).toHaveBeenCalledTimes(1))
    expect(screen.queryByText(/готова к работе/)).toBeNull()
    expect(screen.queryByRole('button', { name: 'Запустить' })).toBeNull()
    pending.settle(ok(null))
    await screen.findByRole('radiogroup')
  })

  it('позволяет повторить запуск при ошибке настройки окна чтения', async () => {
    corpusLocation.mockResolvedValue(location(true))
    overviewStats.mockResolvedValue(ok(bare))
    readerWindow.mockResolvedValueOnce(bad('Не удалось настроить окно чтения.'))
    render(App)
    await screen.findByText('Не удалось настроить окно чтения.')
    expect(await primary()).toHaveTextContent('Запустить')
    expect(corpusTree).not.toHaveBeenCalled()
  })

  /** Довести сборку до названного исхода, начиная от собранного пакета. */
  async function ran(outcome: unknown, stats: CorpusStats = bare): Promise<HTMLElement> {
    buildCorpus.mockResolvedValue(outcome)
    const container = await overPackage(stats)
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
    return container
  }

  /**
   * **На экране отчет этого прогона, а не пересчет пакета.**
   *
   * Числа приходят от самой сборки, и второй раз их никто не считает: пересчет
   * после сборки уже однажды разошелся с манифестом в этом проекте. Проверка
   * держит это тем, что `corpus_stats` знает одни числа, а отчет – другие, и
   * на экране обязаны оказаться отчетные.
   */
  it('показывает отчет прогона, а не ответ corpus_stats', async () => {
    const container = await ran(ok(report({ documents: 24001, groups: 664 })))

    await screen.findByText(/Документов/)
    const counts = Array.from(container.querySelectorAll('.metrics .count')).map(
      (node) => node.textContent,
    )
    expect(counts).toEqual(['24 001', '664', '23 936'])
    expect(screen.queryByText(/Рукописей/)).toBeNull()
    // Оболочка читает разбивку этого пакета, но главные итоги дает сам прогон.
    expect(corpusOverview).toHaveBeenLastCalledWith(PACKAGE)
  })

  it('показывает предупреждения успешной сборки и позволяет открыть опись', async () => {
    const warnings = ['Не удалось сохранить сведения об издании.', 'Не удалось запомнить папку.']
    await ran(ok(report({ warnings })))
    for (const warning of warnings) expect(await screen.findByText(warning)).toBeVisible()
    expect(screen.getByRole('button', { name: 'Запустить' })).toBeEnabled()
  })

  /**
   * **Отчет говорит, где пакет. Технические счетчики в нем скрыты.**
   *
   * Проверка перевернута 08.09.2026, а не удалена: до того дня она требовала,
   * чтобы оба младших счетчика стояли на экране, – теперь требует, чтобы их
   * там не было, и держит границу с той же стороны, с какой ее сдвинули.
   *
   * Числа поданы ненулевыми нарочно. Нулями тест прошел бы и на старом коде –
   * до 07.09.2026 ноль прятал строку сам, – и о снятии не сказал бы ничего.
   * По проводу они идут по-прежнему: сняты с экрана, как счетчики письма
   * 06.09.2026, а не из отчета.
   */
  it('называет пакет, и младших счетчиков на экране нет', async () => {
    const container = await ran(ok(report({ disambiguated: 4, stylesheet_dropped: 7 })))

    expect(await screen.findByText(`Папка библиотеки – ${PACKAGE}`)).toBeInTheDocument()
    expect(screen.queryByText(/Переименовано из-за совпадения/)).toBeNull()
    expect(screen.queryByText(/С лишней ссылкой на оформление/)).toBeNull()
    const counts = Array.from(container.querySelectorAll('.metrics .count')).map(
      (n) => n.textContent,
    )
    expect(counts).toEqual(['23 936', '663', '23 936'])
  })

  /**
   * **Сборка с PDF называет третье число – построенные** (решение владельца
   * 18.10.2026, 4.3).
   *
   * Отказов ровно столько, сколько документов не принимает модель (тех
   * самых 223, которые назвал экран пакета), и строки «Без PDF» нет: она
   * повторила бы известное.
   */
  it('с PDF показывает их число, а отказы модели не повторяет', async () => {
    const container = await ran(
      ok(report({ pdfs: { built: 23713, refused: 223 } })),
      STATS_SAMPLE.manifest,
    )

    await screen.findByText(/^PDF –/)
    const counts = Array.from(container.querySelectorAll('.metrics .count')).map(
      (n) => n.textContent,
    )
    expect(counts).toEqual(['23 936', '663', '23 713'])
    expect(screen.queryByText(/Без PDF/)).toBeNull()
    expect(screen.getByText(/Самая большая группа/)).toHaveTextContent('CTH 832')
    expect(screen.getByText(/Групп из одной рукописи/)).toHaveTextContent('116')
    expect(screen.getByText(/Не могут быть преобразованы/)).toHaveTextContent('223 из 23 936')
    expect(aboutText(container)).toContain('В описи ссылка на такой документ открывает его XML.')
    expect(corpusOverview).toHaveBeenLastCalledWith(PACKAGE)
  })

  /** Отказов больше, чем у модели: это новый факт, и строка его называет. */
  it('называет отказы PDF сверх отказов модели', async () => {
    const container = await ran(ok(report({ pdfs: { built: 23706, refused: 230 } })))

    const line = await screen.findByText(/Без PDF/)
    expect(line.closest('p')?.textContent?.replace(/\s+/g, ' ').trim()).toBe(
      'Без PDF – 230: причины записаны в манифесте пакета',
    )
    const counts = Array.from(container.querySelectorAll('.metrics .count')).map(
      (n) => n.textContent,
    )
    expect(counts).toEqual(['23 936', '663', '23 706'])
  })

  /**
   * Сведений о разметке у пакета нет – число модели неизвестно и считается
   * нулем: строка стоит при любом отказе.
   */
  it('без сведений о разметке называет любой отказ PDF', async () => {
    buildCorpus.mockResolvedValue(ok(report({ pdfs: { built: 23935, refused: 1 } })))
    await overPackage(STATS_SAMPLE.manifest)
    overviewXml.mockResolvedValue(bad('манифест пакета не содержит сведений о разметке'))
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))

    expect(await screen.findByText(/Без PDF/)).toBeInTheDocument()
    expect(screen.getByText(/Самая большая группа/)).toHaveTextContent('CTH 832')
  })

  it('когда все документы прочитаны и переведены, сообщает об этом без пояснения об отказах', async () => {
    buildCorpus.mockResolvedValue(ok(report()))
    await overPackage()
    overviewXml.mockResolvedValue(ok({ ...markup, unread: 0, objected_to: 0 }))
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
    await screen.findByText(/^PDF –/)
    expect(screen.getByText(/Прочитаны все/)).toHaveTextContent('23 936')
    expect(screen.queryByText(/Без PDF|ссылка на такой документ/)).toBeNull()
  })

  it('сохраняет отчет и объяснение PDF, если разбивку из новой папки прочитать не удалось', async () => {
    const other = '/другая папка/TLHdig_Beta_0.3'
    buildCorpus.mockResolvedValue(
      ok(report({ package: other, pdfs: { built: 23713, refused: 223 } })),
    )
    await overPackage(STATS_SAMPLE.manifest)
    overviewStats.mockRejectedValueOnce(new Error('read failed'))
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
    await screen.findByText(`Папка библиотеки – ${other}`)
    expect(corpusOverview).toHaveBeenLastCalledWith(other)
    expect(screen.queryByText(/Самая большая группа/)).toBeNull()
    expect(screen.getByText(/Не могут быть преобразованы/)).toHaveTextContent('223 из 23 936')
    expect(screen.getByRole('button', { name: 'Запустить' })).toBeEnabled()
  })

  it('сохраняет результат сборки при обрыве запроса сводки', async () => {
    buildCorpus.mockResolvedValue(ok(report()))
    await overPackage()
    corpusOverview.mockRejectedValueOnce(new Error('IPC connection closed'))
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))

    expect(await screen.findByRole('heading', { name: /собрана/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Запустить' })).toBeEnabled()
  })

  /**
   * **Отказ шрифтов – своя фраза и обычные действия отказа**, как у прочих
   * неповторимых кодов: собрать по умолчанию или в папку.
   */
  it.each([
    ['font_missing', /Переустановите Aruna/],
    ['font_altered', /не совпадает с записанным/],
  ] as const)('на %s говорит свою фразу и предлагает обычные действия', async (code, phrase) => {
    await ran(bad(failure({ code, phase: null, retryable: false, message: 'a font file' })))

    expect(await screen.findByText(phrase)).toBeInTheDocument()
    expect(await primary()).toHaveTextContent('Собрать по умолчанию')
    expect(buttons()).toEqual(['Собрать по умолчанию', 'Собрать в папку…'])
  })

  /** **Итог всегда называет число PDF**, и при отказах нет тоже. */
  it('всегда называет число PDF', async () => {
    const container = await ran(ok(report()))

    expect(await screen.findByText(/^PDF –/)).toBeInTheDocument()
    const counts = Array.from(container.querySelectorAll('.metrics .count')).map(
      (n) => n.textContent,
    )
    expect(counts).toEqual(['23\u00a0936', '663', '23\u00a0936'])
  })

  it('показывает ошибку запуска и сохраняет отчет', async () => {
    launchReader.mockResolvedValueOnce(bad('Не удалось настроить окно чтения.'))
    await ran(ok(report()))
    await fireEvent.click(await primary())
    expect(await screen.findByText('Не удалось настроить окно чтения.')).toBeInTheDocument()
    expect(await primary()).toBeEnabled()
  })

  it.each(['startup', 'rebuild'] as const)(
    'запускает свежий пакет после сборки в режиме %s',
    async (mode) => {
      const built = FOLDER + '/TLHdig_Beta_0.4'
      corpusLocation.mockResolvedValue(location(false))
      buildCorpus.mockResolvedValue(ok(report({ package: built })))
      render(App, { mode })
      await fireEvent.click(await primary())
      await fireEvent.click(await screen.findByRole('button', { name: 'Запустить' }))
      await vi.waitFor(() => expect(launchReader).toHaveBeenCalledExactlyOnceWith(built))
      expect(readerWindow).not.toHaveBeenCalled()
      expect(corpusTree).not.toHaveBeenCalled()
      expect(screen.queryByRole('radiogroup')).toBeNull()
    },
  )

  /**
   * **Опоздавшее событие законченный экран не переписывает.**
   *
   * Прогресс и отчет идут разными путями, и порядок между ними ничем не
   * гарантирован.
   */
  it('не дает опоздавшему событию стереть отчет', async () => {
    await ran(ok(report()))

    await screen.findByText(/Документов/)
    emit(tock({ stage: 'writing', done: 1, total: 23936 }))
    await tick()

    expect(screen.getByText(/Документов/)).toBeInTheDocument()
    expect(screen.queryByRole('progressbar')).toBeNull()
    expect(screen.queryByText('Записываю документы')).toBeNull()
  })

  /**
   * **Отказ, который стоит повторить, предлагает повтор – и повторяет то же.**
   *
   * Ту же закрепленную запись: кнопка, которая после отказа делает не то же
   * самое, ответила бы не на тот вопрос.
   */
  it('на retryable-отказе предлагает «Повторить» и повторяет тот же прогон', async () => {
    await ran(bad(failure()))

    expect(await screen.findByText(/Не удалось связаться с Zenodo/)).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Собрать не удалось')

    buildCorpus.mockClear()
    await fireEvent.click(await primary())

    expect(buildCorpus).toHaveBeenCalledWith(null)
  })

  /**
   * **Отказ, который повторять нечем, оставляет одно действие – собрать снова.**
   *
   * `retryable: false` значит, что тот же прогон кончится тем же, и менять окну
   * нечего: источник один. Кнопка все же есть – переполненный диск и занятый
   * каталог вывода чинятся снаружи окна, а начать заново после починки нужно
   * чем-то. Экран без единого действия был бы тупиком, и проверка сторожит
   * именно это.
   */
  it('на неповторимом отказе оставляет главным действием «Собрать»', async () => {
    await ran(
      bad(
        failure({
          code: 'distorted',
          retryable: false,
          message: 'KBo 1.1.xml was distorted by normalisation',
        }),
      ),
    )

    expect(await screen.findByText(/Документ изменился при обработке/)).toBeInTheDocument()
    expect(await primary()).toHaveTextContent('Собрать по умолчанию')
    expect(screen.queryByRole('button', { name: 'Повторить' })).toBeNull()
  })

  /**
   * **Остановленный прогон – не поломка.**
   *
   * `cancelled` – единственный исход, который не является неисправностью, и
   * окно говорит о нем словом «Остановлено», а не «не удалось».
   *
   * Прогон здесь начат «Пересобрать», то есть `build(null)`, и подпись
   * поэтому – «Собрать по умолчанию»: правило одно на все окно, подпись следует
   * за поведением. Случай, когда папку выбирали, проверяет следующий тест, и
   * он же несет дефект.
   */
  it('на отмененном прогоне говорит «Остановлено», а не об ошибке', async () => {
    await ran(bad(cancellation()))

    expect(await screen.findByText(/Остановлено во время подготовки архива/)).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Остановлено')
    expect(screen.queryByText(/не удалось/)).toBeNull()
    expect(await primary()).toHaveAccessibleName('Собрать по умолчанию')
  })

  /**
   * **У каждого кода ядра своя русская фраза, и английской на экране не остается.**
   *
   * Таблица здесь повторяет таблицу окна, и это не дублирование, а предмет
   * проверки: текст, который читает человек, и есть договор с ним. Коды взяты
   * из `Failure::of` в `cli/src/app.rs` – все, кроме `cancelled`, у которого
   * фраза своя по фазе – плюс `broken`, который окно ставит себе само, когда
   * обрывается мост.
   */
  it.each([
    ['network', /Не удалось связаться с Zenodo/],
    ['server_busy', /Zenodo временно недоступен/],
    ['http', /Zenodo не предоставил архив этого издания/],
    ['truncated', /Загрузка оборвалась на полпути/],
    ['oversized', /Ответ оказался длиннее, чем сервер сам объявил/],
    ['checksum', /Полученный архив отличается от архива, указанного издателем/],
    ['archive_unreadable', /Архив не читается: он поврежден/],
    ['archive_empty', /В архиве нет ни одного документа XML/],
    ['archive_too_many_entries', /В архиве больше записей, чем Aruna может безопасно обработать/],
    ['document_too_large', /Один документ в архиве больше допустимого предела/],
    ['distorted', /Документ изменился при обработке сверх допустимого/],
    [
      'package_too_large',
      /Со следующим файлом пакет превысил бы допустимый размер\. Сборка остановлена до записи этого файла/,
    ],
    ['package_invalid', /Пакет собран, но не сошелся со своей же моделью/],
    ['package_incomplete', /Записано меньше документов, чем было размечено/],
    ['no_output_directory', /Не удалось определить папку загрузок/],
    ['destination_not_ours', /В выбранной папке лежит что-то, чего программа не создавала/],
    ['publish_busy', /В ту же папку сейчас пишет другой запуск Aruna/],
    ['rollback_failed', /Публикация не удалась. Откат тоже не завершился/],
    ['output_locked', /Прежнюю опись не удалось заменить/],
    ['io', /Диску не удалось отдать или принять файл/],
    ['font_missing', /Приложение установлено не полностью/],
    ['font_altered', /Файл шрифта не совпадает с записанным/],
    ['broken', /Связь с ядром программы оборвалась/],
  ])('на отказе %s говорит по-русски', async (code, said) => {
    await ran(bad(failure({ code, message: 'core said this in English' })))

    expect(await screen.findByText(said)).toBeInTheDocument()
    // Безусловно: фразы ядра на экране нет, и второй строки тоже. Два кода, у
    // которых она есть, проверяет следующий тест – в этой таблице их нет.
    expect(screen.queryByText('core said this in English')).toBeNull()
  })

  it('на незнакомом коде показывает русское пояснение', async () => {
    await ran(bad(failure({ code: 'quantum_flux', message: 'the core says something new' })))
    expect(await screen.findByText(/Программа не смогла объяснить причину/)).toBeInTheDocument()
    expect(screen.queryByText('the core says something new')).toBeNull()
  })

  /**
   * **Четырем кодам подробность нужна, и она приходит второй строкой.**
   *
   * `collision` называет два исходных документа, `folder_collision` – две
   * группы и первый документ каждой, `archive_duplicate` – имя записи,
   * `pdf_invariant` – документ, чей PDF нарушил правило программы, или
   * семейство шрифта, которого в наборе нет. Больше этих имен читателю взять
   * неоткуда: разобраться он может только по ним. Остальным кодам вторая строка не положена – у них фраза ядра ничего
   * не добавляет к сказанному по-русски.
   */
  it.each([
    [
      'collision',
      /Два документа претендуют на одно место в пакете/,
      'CTH 1: KBo 22.5 – a.xml, b.xml',
    ],
    [
      'folder_collision',
      /Две группы CTH записаны по-разному, а на диске легли бы в одну папку/,
      'CTH 5a / CTH 5A – a.xml, b.xml',
    ],
    ['archive_duplicate', /В архиве два документа с одним и тем же именем/, 'KBo 22.5.xml'],
    [
      'pdf_invariant',
      /^Сборка PDF остановилась на ошибке программы, пакет не опубликован\. Ваши файлы и прежний пакет не тронуты\.$/,
      'CTH 12/IBoT 1.3.xml',
    ],
    [
      'pdf_invariant',
      /^Сборка PDF остановилась на ошибке программы, пакет не опубликован\. Ваши файлы и прежний пакет не тронуты\.$/,
      'Noto Serif',
    ],
  ])(
    'на отказе %s говорит по-русски и дает подробность второй строкой',
    async (code, said, detail) => {
      await ran(bad(failure({ code, message: detail })))

      expect(await screen.findByText(said)).toBeInTheDocument()
      expect(screen.getByText(detail)).toBeInTheDocument()
    },
  )

  /**
   * **Английской фразы ядра читатель не видит, а видит русское пояснение по фазе.**
   *
   * `message` у ядра один на оба входа и написан по-английски – «cancelled
   * during obtaining». В русском окне это единственный отказ, который читатель
   * встречает на обычном пути, поэтому фразу для него составляет окно, а фазу
   * берет с провода. Проверяются все пять фаз ядра и запасной случай, когда
   * фазы нет: `phase` на проводе объявлен как `string | null`.
   */
  it.each([
    ['obtaining', /Остановлено во время подготовки архива/],
    ['parsing', /Остановлено во время чтения архива/],
    ['exporting', /Остановлено во время подготовки пакета/],
    ['validating', /Остановлено во время проверки временной копии/],
    ['publishing', /Остановлено перед самой заменой пакета/],
  ])('на отмене в фазе %s говорит по-русски', async (phase, expected) => {
    await ran(bad(cancellation({ phase })))

    expect(await screen.findByText(expected)).toBeInTheDocument()
    // Прежнего пакета может не быть – первая сборка или новая папка, – и
    // окно этого не знает; безусловное «остался на месте» было неправдой
    // (заслон 26.09.2026).
    expect(screen.queryByText(/прежний пакет остался/i)).toBeNull()
    expect(screen.queryByText(/cancelled during/)).toBeNull()
  })

  /** **Отмена без фазы тоже объясняется по-русски, а не пустой строкой.** */
  it('на отмене без фазы дает запасное пояснение', async () => {
    await ran(bad(cancellation({ phase: null, message: 'cancelled' })))

    expect(
      await screen.findByText(/Остановлено\. Прежний пакет, если он был, остался на месте\./),
    ).toBeInTheDocument()
    expect(screen.queryByText('cancelled')).toBeNull()
  })

  /**
   * **Отмена не забывает выбранную папку.**
   *
   * Ядро метит любую отмену `retryable: false`, потому что `retryable` –
   * совет о неисправности, а останавливали здесь не ее. До 19.09.2026 у окна
   * не было своей ветки отмены, и отмененный прогон уходил в ветку
   * неповторимого отказа, где главное действие – `build(null)`: папка,
   * выбранную которой человек только что назвал, забывалась, и следующий
   * прогон уходил в загрузки.
   *
   * Проверка стоит на том, куда уходит повтор, а не на подписи: подпись –
   * следствие. Зубы показаны пробой – со снятой веткой отмены в команду
   * приходит `null`.
   */
  it('после отмены собирает в ту же папку, какую выбирали', async () => {
    const run = deferred<unknown>()
    open.mockResolvedValue(FOLDER)
    buildCorpus.mockReturnValue(run.promise)
    await overNothing()

    await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))
    await vi.waitFor(() => expect(buildCorpus).toHaveBeenCalledWith(FOLDER))
    await screen.findByRole('button', { name: 'Отменить' })

    await fireEvent.click(await primary())
    run.settle(bad(cancellation()))
    await screen.findByRole('heading', { level: 1, name: 'Остановлено' })

    // Подпись снимается до нажатия: после него главной кнопкой станет
    // «Отменить» – пошел следующий прогон.
    const label = (await primary()).textContent?.trim()

    buildCorpus.mockClear()
    buildCorpus.mockReturnValue(deferred<unknown>().promise)
    await fireEvent.click(await primary())

    expect(buildCorpus).toHaveBeenCalledWith(FOLDER)
    // Подпись – следствие: обещать умолчание кнопка не вправе.
    expect(label).toBe('Собрать')
  })
})

/**
 * **Подписка не переживает окно.**
 *
 * `listen` возвращает отписку, и §4 контракта числит утекшие слушатели Tauri
 * среди того, что фронтенд обязан проверять.
 */
/**
 * **Сборка всегда с PDF, и выбирать окну нечего.** Ни в одном состоянии нет
 * поля ввода, у каждого состояния – ровно свой набор кнопок, и каждая сборка
 * и пересборка зовет `build_corpus` с одним аргументом – папкой.
 */
it('ни в одном состоянии не дает выбора сверх папки', async () => {
  const run = deferred<unknown>()
  buildCorpus.mockReturnValueOnce(run.promise)
  const noInput = () => expect(document.querySelectorAll('input')).toHaveLength(0)

  await overPackage()
  noInput()
  expect(buttons()).toEqual(['Запустить', 'Пересобрать', 'Собрать в папку…'])

  await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
  await screen.findByRole('button', { name: 'Отменить' })
  noInput()
  expect(buttons()).toEqual(['Отменить'])

  run.settle(ok(report()))
  await screen.findByText(/Документов/)
  noInput()
  expect(buttons()).toEqual(['Запустить', 'Пересобрать', 'Собрать в папку…'])

  buildCorpus.mockResolvedValueOnce(
    bad(failure({ code: 'font_missing', phase: null, retryable: false })),
  )
  await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
  expect(await primary()).toHaveTextContent('Собрать по умолчанию')
  noInput()
  expect(buttons()).toEqual(['Собрать по умолчанию', 'Собрать в папку…'])

  open.mockResolvedValue(FOLDER)
  buildCorpus.mockResolvedValueOnce(ok(report()))
  await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))
  await screen.findByText(/Документов/)

  expect(buildCorpus.mock.calls).toEqual([[null], [null], [FOLDER]])
})

it('не начинает сборку по ответу диалога после закрытия окна', async () => {
  corpusLocation.mockResolvedValue(location(false))
  const pending = deferred<string>()
  open.mockReturnValueOnce(pending.promise)
  const { unmount } = render(App)
  await fireEvent.click(await screen.findByRole('button', { name: 'Собрать в папку…' }))
  expect(open).toHaveBeenCalledTimes(1)
  unmount()
  pending.settle(FOLDER)
  await pending.promise
  await tick()
  expect(buildCorpus).not.toHaveBeenCalled()
})

it('не заменяет ручную сборку запоздалым выбором папки', async () => {
  const pending = deferred<string>()
  open.mockReturnValueOnce(pending.promise)
  buildCorpus.mockReturnValue(deferred<unknown>().promise)
  await overNothing()
  await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))
  await fireEvent.click(screen.getByRole('button', { name: 'Собрать по умолчанию' }))
  pending.settle(FOLDER)
  await pending.promise
  await tick()
  expect(buildCorpus.mock.calls).toEqual([[null]])
})

it('снимает подписку на прогресс при каждом закрытии окна', async () => {
  corpusLocation.mockResolvedValue(location(false))
  const { unmount } = render(App)

  await vi.waitFor(() => expect(listen).toHaveBeenCalledTimes(1))
  unmount()

  await vi.waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1))

  const second = render(App)
  await vi.waitFor(() => expect(listen).toHaveBeenCalledTimes(2))
  second.unmount()

  await vi.waitFor(() => expect(unlisten).toHaveBeenCalledTimes(2))
})

it('игнорирует события и результат сборки после закрытия окна', async () => {
  const state = new WindowState()
  const actions = windowActions(state)
  const pending = deferred<ReturnType<typeof ok<BuildReport>>>()
  buildCorpus.mockReturnValueOnce(pending.promise)
  const close = actions.subscribe()
  const result = actions.build(null)
  close()
  emit(tock())
  pending.settle(ok(report()))
  await result
  expect(state.screen).toMatchObject({ kind: 'building', progress: null })
  expect(corpusOverview).not.toHaveBeenCalled()
  expect(unlisten).toHaveBeenCalledOnce()
})

it('не сообщает об устаревшем отказе подписки после закрытия окна', async () => {
  const state = new WindowState()
  listen.mockRejectedValueOnce(new Error('Нет окна.'))
  const close = windowActions(state).subscribe()
  close()
  await tick()
  await tick()
  expect(state.trouble).toBeNull()
})

it('снимает подписку даже при регистрации после закрытия окна', async () => {
  corpusLocation.mockResolvedValue(location(false))
  const pending = deferred<() => void>()
  listen.mockReturnValueOnce(pending.promise)
  const { unmount } = render(App)
  await vi.waitFor(() => expect(listen).toHaveBeenCalledTimes(1))
  unmount()
  expect(unlisten).not.toHaveBeenCalled()
  pending.settle(unlisten)
  await vi.waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1))
})

describe('проверка издания при открытии библиотеки', () => {
  const previous = 'Издание корпуса – Beta 0.3 (2026-05-21).'
  const current = 'Издание корпуса – Beta 0.4 (2026-11-19).'

  it('собирает только подтвержденное новое издание', async () => {
    const answer = deferred<ReturnType<typeof ok<boolean>>>()
    const updating = deferred<ReturnType<typeof ok<BuildReport>>>()
    overviewEdition.mockResolvedValueOnce(ok(previous)).mockResolvedValue(ok(current))
    corpusUpdate.mockReturnValue(answer.promise)
    buildUpdate.mockReturnValue(updating.promise)
    await overPackage()
    expect(screen.getByText(previous)).toBeInTheDocument()
    answer.settle(ok(true))
    await screen.findByRole('heading', { name: /Обновляю библиотеку/ })
    updating.settle(ok(report()))
    expect(await screen.findByText(current)).toBeInTheDocument()
    expect(buildUpdate).toHaveBeenCalledTimes(1)
    expect(buildUpdate).toHaveBeenCalledWith(PACKAGE)
    expect(buildCorpus).not.toHaveBeenCalled()
  })

  it.each([
    { code: 'checksum', cancelled: false },
    { code: 'cancelled', cancelled: true },
  ])(
    'возвращается к прежней библиотеке после автоматического обновления с исходом $code',
    async (cause) => {
      const answer = deferred<ReturnType<typeof ok<boolean>>>()
      overviewEdition.mockResolvedValue(ok(previous))
      corpusUpdate.mockReturnValue(answer.promise)
      buildUpdate.mockResolvedValue(bad(failure({ ...cause, retryable: false })))
      await overPackage()
      answer.settle(ok(true))
      expect(await screen.findByText(/Можно открыть прежнюю библиотеку/)).toBeInTheDocument()
      await fireEvent.click(screen.getByRole('button', { name: 'Запустить' }))
      await vi.waitFor(() => expect(launchReader).toHaveBeenCalledWith(PACKAGE))
    },
  )

  it('пересобирает библиотеку в последней успешно выбранной папке', async () => {
    open.mockResolvedValue(FOLDER)
    buildCorpus.mockResolvedValue(ok(report({ package: FOLDER + '/TLHdig' })))
    await overNothing()
    await fireEvent.click(screen.getByRole('button', { name: 'Собрать в папку…' }))
    await fireEvent.click(await screen.findByRole('button', { name: 'Пересобрать' }))
    expect(buildCorpus.mock.calls).toEqual([[FOLDER], [FOLDER]])
  })

  it('не запускает вторую сборку по запоздалому ответу после ручного выбора', async () => {
    const answer = deferred<ReturnType<typeof ok<boolean>>>()
    overviewEdition.mockResolvedValue(ok(previous))
    corpusUpdate.mockReturnValue(answer.promise)
    buildCorpus.mockReturnValue(deferred<unknown>().promise)
    await overPackage()
    await fireEvent.click(screen.getByRole('button', { name: 'Пересобрать' }))
    answer.settle(ok(true))
    await tick()
    expect(buildCorpus).toHaveBeenCalledTimes(1)
    expect(buildUpdate).not.toHaveBeenCalled()
  })

  it('позволяет читать сохраненную библиотеку при обрыве связи с ядром во время проверки издания', async () => {
    overviewEdition.mockResolvedValue(ok(previous))
    corpusUpdate.mockRejectedValueOnce(new Error('IPC'))
    await overPackage()
    expect(await screen.findByText(/можно читать без сети/)).toBeInTheDocument()
    await fireEvent.click(screen.getByRole('button', { name: 'Запустить' }))
    await vi.waitFor(() => expect(launchReader).toHaveBeenCalledWith(PACKAGE))
    expect(buildUpdate).not.toHaveBeenCalled()
  })

  it.each([ok(false), bad('Проверка Zenodo временно недоступна.')])(
    'сохраняет доступ к прежнему изданию без обновления',
    async (result) => {
      overviewEdition.mockResolvedValue(ok(previous))
      corpusUpdate.mockResolvedValue(result)
      await overPackage()
      expect(buildUpdate).not.toHaveBeenCalled()
      if (result.status === 'error')
        expect(await screen.findByText(result.error)).toBeInTheDocument()
      await fireEvent.click(screen.getByRole('button', { name: 'Запустить' }))
      await vi.waitFor(() => expect(launchReader).toHaveBeenCalledWith(PACKAGE))
    },
  )
})
