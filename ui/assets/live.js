const cards = document.querySelector("[data-live]");

if (cards) {
  const source = new EventSource(cards.dataset.live);

  source.addEventListener("finding", (message) => {
    if (document.getElementById(`finding-${message.lastEventId}`)) {
      return;
    }
    cards.insertAdjacentHTML("afterbegin", message.data);
  });

  source.addEventListener("missed", () => {
    source.close();
    document.querySelector(".missed").hidden = false;
  });
}
