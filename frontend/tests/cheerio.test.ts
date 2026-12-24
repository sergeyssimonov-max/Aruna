import { createRequire } from 'node:module'
import { expect, it } from 'vitest'

// Проверяем именно дерево WebdriverIO. Cheerio и css-select ожидают isTag
// у адаптера domutils, хотя с версии 4 его предоставляет domhandler.
const fromCli = createRequire(createRequire(import.meta.url).resolve('@wdio/cli'))
const fromDriver = createRequire(fromCli.resolve('webdriverio'))

it.each([false, true])('Cheerio в WebdriverIO выбирает и изменяет узлы (xml=%s)', (xml) => {
  const { load } = fromDriver('cheerio')
  const $ = load('<main><p id="a">𒀀 &amp; š</p><p>B</p></main>', { xml })
  expect($('main > p:first-child').text()).toBe('𒀀 & š')
  expect($('#a').next().text()).toBe('B')
  $('p').last().remove()
  $('main').append('<p>C</p>')
  expect($('p').text()).toBe('𒀀 & šC')
  expect(load($.html(), { xml })('p').text()).toBe('𒀀 & šC')
})
