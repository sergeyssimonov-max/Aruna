<script lang="ts">
  import { onMount } from 'svelte'
  import { watchThemeChoice } from './theme.svelte'
  import ReaderScreen from './reader/ReaderScreen.svelte'
  import { readerApi } from './reader/api'
  import { describeProgress } from './build-progress'
  import { detailed, explain } from './failure-text'
  import { windowActions } from './window-ipc'
  import { WindowState } from './window-state.svelte'

  // Повторную сборку можно открыть отдельно от обычного запуска.
  const {
    mode = 'startup',
    readerPackage,
  }: { mode?: 'startup' | 'rebuild'; readerPackage?: string } = $props()
  const state = new WindowState()
  const { subscribe, load, build, pickFolder, stop, launch } = windowActions(state)
  onMount(watchThemeChoice)
  onMount(() => {
    if (readerPackage !== undefined) {
      state.screen = { kind: 'reader', package: readerPackage }
      return
    }
    const unsubscribe = subscribe()
    void load(mode)
    return unsubscribe
  })
  const screen = $derived(state.screen)
  const showFontWarning = $derived(
    state.startupFontCheckFailed &&
      (screen.kind === 'reading' ||
        screen.kind === 'absent' ||
        screen.kind === 'present' ||
        screen.kind === 'unreadable'),
  )

  const CORPUS = 'Thesaurus Linguarum Hethaeorum Digitalis'

  // Одинаковый неразрывный разделитель тысяч в jsdom и WKWebView, независимо от ICU.
  function spaced(value: number): string {
    return String(value).replace(/\B(?=(\d{3})+(?!\d))/g, ' ')
  }

  const heading: string = $derived.by(() => {
    switch (screen.kind) {
      case 'reader':
        return ''
      case 'reading':
        return `Проверка библиотеки`
      case 'absent':
        return `Библиотеки ${CORPUS} здесь еще нет`
      case 'present':
        return `Библиотека ${CORPUS} готова к работе`
      case 'unreadable':
        return `Не удалось прочитать сведения о библиотеке ${CORPUS}`
      case 'building':
        return screen.previousPackage === null
          ? `Собираю библиотеку ${CORPUS}`
          : `Обновляю библиотеку ${CORPUS}`
      case 'built':
        return `Библиотека ${CORPUS} собрана`
      case 'failed':
        return screen.failure.cancelled ? 'Остановлено' : 'Собрать не удалось'
    }
  })
</script>

{#if screen.kind === 'reader'}
  <ReaderScreen pkg={screen.package} api={readerApi} />
{:else}
  <main class="builder">
    <div
      class={[
        'ready',
        { compact: showFontWarning || screen.kind === 'present' || screen.kind === 'built' },
      ]}
    >
      <h1>{heading}</h1>
      {#if showFontWarning}
        <p class="note" role="status">
          Не удалось проверить шрифты для PDF. Переустановите Aruna из установочного образа. Уже
          собранную библиотеку можно открыть.
        </p>
      {/if}

      {#if screen.kind === 'reading'}
        <p class="about">Читаю сведения о сохраненной описи…</p>
      {:else if screen.kind === 'absent'}
        <p class="about">
          Aruna проверит издание TLHdig на Zenodo и соберет библиотеку рукописей. Опись и документы
          доступны без сети. Сборка обычно занимает несколько минут.
        </p>
      {:else if screen.kind === 'present' || screen.kind === 'built'}
        {const spread = $derived(screen.kind === 'present' ? screen.stats.spread : screen.spread)}
        {const markup = $derived(screen.markup)}
        {#if state.edition}<p class="where">{state.edition}</p>{/if}
        {#if screen.kind === 'present'}
          <p class="metrics">
            <span>Рукописей – <span class="count">{spaced(screen.stats.manuscripts)}</span></span>
            <span>Групп CTH – <span class="count">{spaced(screen.stats.groups)}</span></span>
          </p>
        {:else}
          <p class="metrics">
            <span>Документов – <span class="count">{spaced(screen.report.documents)}</span></span>
            <span>Групп CTH – <span class="count">{spaced(screen.report.groups)}</span></span>
            <span>PDF – <span class="count">{spaced(screen.report.pdfs.built)}</span></span>
          </p>
        {/if}
        <!--
        Разбивка стоит отдельной строкой: итоги выше – это ответ на вопрос
        «что собрано», а эти две – на вопрос «как оно устроено», который задают
        вторым. Строки нет вовсе, когда групп нет: нулями она сказала бы о
        пустом пакете больше, чем о нем известно.
      -->
        {#if spread?.largest}
          <p class="spread">
            <span>
              Самая большая группа – <span class="count">{spread.largest.label}</span>
              ({spaced(spread.largest.fragments)})
            </span>
            <span>
              Групп из одной рукописи –
              <span class="count">{spaced(spread.singletons)}</span>
            </span>
          </p>
        {/if}
        <!--
        Что разборщик сказал о документах – в своей обертке: `.ready`
        отделяет разные сообщения, а здесь строки одного – счетчик и, когда об этих
        документах есть что сказать, абзацы под ним. Класс `.markup` отделяет
        разметку от итогов выше, и на него опираются тесты. Веток у счетчика
        три – «прочитаны все», «столько-то не могут быть преобразованы в PDF»
        и, для пакета без счета модели, «программа не прочитала столько-то».

        Блока нет вовсе, когда сведений нет: пакет, собранный до 06.09.2026,
        секции `xml` в манифесте не несет, и отказ команды `corpus_xml` – это
        он и есть, а не поломка.

        Крупным числом стоит `objected_to` – множество, которое не принимает
        модель документа (`cli/src/document.rs`), и последствие «не попадут в
        PDF» есть только у него. 206 – классификация разборщика, и до
        13.09.2026 это число стояло здесь на его месте, с последствием,
        принадлежащим 223.

        Третья ветка – пакет, собранный 06.09–10.09.2026: секция `xml` в нем
        есть, а счета модели нет, и `objected_to` приходит нулем. 206 там
        показано под своим собственным вопросом – что программа не прочитала,
        – и без последствия для PDF: приписать его этому числу значило бы
        повторить ту самую подмену.
      -->
        {#if markup}
          <div class="markup">
            {#if markup.objected_to > 0}
              <p class="spread">
                <span>
                  Не могут быть преобразованы в PDF –
                  <span class="count">{spaced(markup.objected_to)}</span>
                  из {spaced(markup.documents)}
                </span>
              </p>
              <p class="markup-about">Причина – особенности исходной разметки.</p>
              <p class="markup-about">
                Все эти рукописи сохранены в библиотеке в формате XML.
                {#if screen.kind === 'built'}
                  В описи ссылка на такой документ открывает его XML.
                {/if}
              </p>
            {:else if markup.unread === 0}
              <p class="spread">
                <span>
                  Прочитаны все – <span class="count">{spaced(markup.documents)}</span>
                </span>
              </p>
            {:else}
              <p class="spread">
                <span>
                  Программа не прочитала –
                  <span class="count">{spaced(markup.unread)}</span>
                  из {spaced(markup.documents)}
                </span>
              </p>
              <p class="markup-about">
                В этих документах нарушена разметка XML. Исходные файлы сохранены в библиотеке.
              </p>
            {/if}
          </div>
        {/if}
        {#if screen.kind === 'built'}
          {#if screen.report.pdfs.refused > (markup?.objected_to ?? 0)}
            <p class="spread">
              <span>
                Без PDF – <span class="count">{spaced(screen.report.pdfs.refused)}</span>: причины
                записаны в манифесте пакета
              </span>
            </p>
          {/if}
          <p class="where">Папка библиотеки – {screen.report.package}</p>
          {#each screen.report.warnings as warning (warning)}
            <p class="where">{warning}</p>
          {/each}
        {/if}
      {:else if screen.kind === 'building'}
        {const { stage, fraction, pdfTally } = $derived(describeProgress(screen.progress))}
        <p class="stage">{screen.control === 'complete' ? 'Готовлю отчет' : stage}</p>
        <!-- Без aria-valuenow полоса сообщает о работе с неизвестной длительностью. -->
        <div
          class="bar"
          role="progressbar"
          aria-label="Ход сборки"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={fraction ?? undefined}
        >
          {#if fraction === null}
            <div class="bar-waiting"></div>
          {:else}
            <div class="bar-fill" style="width: {fraction}%"></div>
          {/if}
        </div>
        <!-- Решение 4.1 от 18.10.2026. Число обработанных документов включает отказы PDF. -->
        {#if pdfTally !== null}
          <p class="metrics">
            <span>
              Обработано – <span class="count">{spaced(pdfTally.done)}</span> из
              <span class="count">{spaced(pdfTally.total)}</span>, PDF построено –
              <span class="count">{spaced(pdfTally.built)}</span>
            </span>
          </p>
        {/if}
        {#if screen.manuscripts !== null}
          <p class="metrics">
            <span>Рукописей – <span class="count">{spaced(screen.manuscripts)}</span></span>
            {#if screen.groups !== null}
              <span>Групп CTH – <span class="count">{spaced(screen.groups)}</span></span>
            {/if}
          </p>
        {/if}
        {#if screen.note}
          <p class="note">{screen.note}</p>
        {/if}
      {:else if screen.kind === 'failed'}
        <p class="about">{explain(screen.failure)}</p>
        <!--
        Для кодов из `detailed` выводится сообщение ядра целиком. Оно может
        содержать длинное имя файла или путь.
      -->
        {#if detailed.has(screen.failure.code)}
          <p class="where">{screen.failure.message}</p>
        {/if}
      {/if}

      <!-- Сохраняем на экране доступные сведения и поясняем частичный отказ. -->
      {#if state.trouble}
        <p class="failure">{state.trouble}</p>
      {/if}
    </div>

    <div class="foot">
      <div class="controls">
        {#if screen.kind === 'building'}
          <button
            type="button"
            class="control"
            data-testid="primary"
            disabled={screen.control !== 'running'}
            onclick={() => void stop()}
          >
            {#if screen.control === 'running'}
              Отменить
            {:else if screen.control === 'stopping'}
              Останавливаю…
            {:else}
              Завершаю…
            {/if}
          </button>
        {:else if screen.kind === 'present'}
          {const packagePath = $derived(screen.package)}
          <button
            type="button"
            class="control"
            data-testid="primary"
            disabled={state.launching}
            onclick={() => void launch(packagePath)}
          >
            Запустить
          </button>
          <button
            type="button"
            class="control control-quiet"
            onclick={() => void build(state.destination)}
          >
            Пересобрать
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'built'}
          {const packagePath = $derived(screen.report.package)}
          <button
            type="button"
            class="control"
            data-testid="primary"
            disabled={state.launching}
            onclick={() => void launch(packagePath)}
          >
            Запустить
          </button>
          <button
            type="button"
            class="control control-quiet"
            onclick={() => void build(state.destination)}
          >
            Пересобрать
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'failed' && screen.failure.cancelled}
          <!--
          У отмены ветка своя, и вот почему она нужна. Ядро метит любую отмену
          `retryable: false`, и это верно: `retryable` – совет о неисправности,
          а остановил прогон человек, неисправности не было. Окно же читало
          один этот флаг, и отмененный прогон уходил в ветку неповторимого
          отказа, где главное действие – `build(null)`. Папка, которую человек
          только что выбрал, забывалась, а тернарник `cancelled ? …` в соседней
          ветке был мертв: провод такой формы не выдает.

          Повтор повторяет тот же прогон – ту же запись и ту же папку, если ее
          выбирали. Подпись следует за поведением: «по умолчанию» стоит там и
          только там, где зовут `build(null)`.
        -->
          <button
            type="button"
            class="control"
            data-testid="primary"
            onclick={() => void build(state.destination)}
          >
            {state.destination === null ? 'Собрать по умолчанию' : 'Собрать'}
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'failed' && screen.failure.retryable}
          <!--
          Повтор проверяет издание заново и сохраняет выбранную папку.
        -->
          <button
            type="button"
            class="control"
            data-testid="primary"
            onclick={() => void build(state.destination)}
          >
            Повторить
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'failed'}
          <!--
          Отказ, который не помечен `retryable`, второй попыткой обычно не
          лечится: тот же прогон кончится тем же. Пока у окна был выбор архива,
          он и стоял здесь главным действием – единственное, что можно было
          изменить. Источник теперь один, и назвать другой окну нечем.

          Кнопка все же стоит, и не для вида: переполненный диск, занятый
          каталог вывода, столкновение имен в нем – это чинится снаружи окна, и
          после починки нужно чем-то начать заново. Второе, что здесь можно
          изменить, не выходя из окна, – папка: рядом стоит ее выбор, и занятый
          каталог вывода обходится другим каталогом. Экран без единого действия
          был бы тупиком. Обещания успеха кнопка не дает, поэтому названа
          «Собрать по умолчанию», а не «Повторить».
        -->
          <button
            type="button"
            class="control"
            data-testid="primary"
            onclick={() => void build(null)}
          >
            Собрать по умолчанию
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'unreadable'}
          <button
            type="button"
            class="control"
            data-testid="primary"
            onclick={() => void build(null)}
          >
            Собрать по умолчанию
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {:else if screen.kind === 'absent'}
          <button
            type="button"
            class="control"
            data-testid="primary"
            onclick={() => void build(null)}
          >
            Собрать по умолчанию
          </button>
          <button type="button" class="control control-quiet" onclick={() => void pickFolder()}>
            Собрать в папку…
          </button>
        {/if}
      </div>
      {#if screen.kind === 'building' && screen.control === 'stopping'}
        <p class="patience" role="status">
          Остановка может занять несколько секунд. Дожидаюсь завершения текущей операции и очистки
          временных файлов.
        </p>
      {:else if screen.kind === 'building' && screen.control === 'publishing'}
        <p class="patience" role="status">
          Публикация началась. Чтобы сохранить библиотеку, прерывать ее уже нельзя.
        </p>
      {/if}
    </div>
  </main>
{/if}

<style>
  .markup {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    max-width: 100%;
  }
</style>
