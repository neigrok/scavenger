const list = document.querySelector("[data-live]");

if (list) {
  const source = new EventSource(list.dataset.live);

  source.addEventListener("item", (message) => {
    const template = document.createElement("template");
    template.innerHTML = message.data;
    const item = template.content.firstElementChild;
    if (item.id && document.getElementById(item.id)) {
      return;
    }
    list.insertAdjacentElement(list.dataset.liveInsert, item);
  });

  source.addEventListener("missed", () => {
    source.close();
    document.querySelector(".missed").hidden = false;
  });
}
