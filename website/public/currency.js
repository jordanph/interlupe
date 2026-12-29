const currency = document.querySelector("#currency")

function updatePrices() {
  const { value, dataset } = currency.selectedOptions[0]
  const format = new Intl.NumberFormat(navigator.language, {
    style: "currency",
    currency: value,
  })
  for (const price of document.querySelectorAll("[data-aud]")) {
    price.textContent = format.format(Number(price.dataset.aud) * Number(dataset.rate))
  }
}

// Only use explicit regions. A language alone doesn't identify a country.
if (typeof Intl.Locale === "function") {
  const region = new Intl.Locale(navigator.language).region
  const match = Array.from(currency.options).find(option =>
    option.dataset.regions.split(" ").includes(region)
  )
  currency.value = match?.value ?? "AUD"
}
currency.addEventListener("change", updatePrices)
updatePrices()
document.querySelector("#currency-label").hidden = false
