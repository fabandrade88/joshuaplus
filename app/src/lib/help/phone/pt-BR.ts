import type { PhoneHelp } from "./types";

export const phoneHelpPtBR: PhoneHelp = {
  start: {
    title: "Primeiros passos",
    line: "Da sua música aos instrumentos",
    steps: [
      {
        iphone: "Toque em {phone.import} e escolha uma música sua no app Arquivos, deste aparelho ou do iCloud Drive.",
        android: "Toque em {phone.import} e escolha uma música sua, deste aparelho ou do Google Drive.",
      },
      "Toque na música para abrir e em ▶ para ouvir. O Joshua+ acha o andamento e põe um clique no tempo dela.",
      "Toque em {phone.separateAll} e cada instrumento ganha o seu próprio volume.",
      "Na primeira vez, o app pede para baixar o motor de separação. Depois ele funciona sem internet. Deixe o Joshua+ aberto enquanto ele separa.",
      "Use arquivos seus, como MP3, M4A, WAV ou FLAC. Músicas baixadas em serviços de streaming são protegidas e não abrem em outros apps.",
    ],
  },
  folders: {
    title: "Pastas de música",
    line: "A pasta inteira, sem copiar",
    steps: [
      {
        iphone: "Com {phone.catalog.add}, o Joshua+ mostra todas as músicas de uma pasta sua. Elas continuam onde estão.",
        android: "Com {phone.catalog.add}, o Joshua+ mostra todas as músicas de uma pasta sua. Elas continuam onde estão. A pasta Download em si não pode ser escolhida, mas uma pasta dentro dela pode.",
      },
      "Uma música só é copiada para o app quando você a abre ou separa. Assim, a pasta não ocupa espaço.",
      "Pôs músicas novas na pasta? Toque nesta seta, ao lado do nome da pasta, e elas aparecem.",
    ],
  },
  mix: {
    title: "Volumes e clique",
    line: "Toque no lugar de um instrumento",
    steps: [
      "Arraste a barra de um instrumento para mudar o volume dele.",
      "M silencia o instrumento, para você tocar no lugar dele. S deixa só ele tocando.",
      "Toque no desenho do instrumento para ver mais ajustes, como o lado de onde ele soa.",
      "O clique fica logo abaixo dos instrumentos. Se ele não estiver no tempo, abra {phone.click.settings} e bata {tempo.tap} junto com a música.",
    ],
  },
  practice: {
    title: "Estudar",
    line: "Mais devagar, em outro tom",
    steps: [
      "Em {phone.speed.title}, a música toca mais devagar ou em outro tom. {phone.speed.reset} desfaz.",
      "No {phone.bars.title}, segure o compasso em que o trecho começa e toque no último. O trecho fica se repetindo.",
      "Ligue {guide.chords} e {guide.lyrics} para acompanhar enquanto toca. Se a música não tiver letra, toque em {phone.lyrics.lookUp}.",
    ],
  },
  record: {
    title: "Gravar",
    line: "Você tocando junto com a música",
    steps: [
      "Use fones, de preferência com fio. Com o alto-falante, o microfone grava a música também.",
      "Tem uma interface de áudio? Conecte-a, toque em {phone.input.title} e escolha o canal: a barra dele se mexe quando você toca.",
      "Toque em ● para gravar junto com a música e em {phone.record.stop} para terminar.",
      "A gravação fica guardada como você tocou. Ajuste o volume dela na barra. Com os instrumentos separados, {mix.balanceShort} a põe no lugar do instrumento original.",
      "A gravação soa atrasada ou adiantada? Acerte em {phone.takes.timing}.",
    ],
  },
  video: {
    title: "Gravar com vídeo",
    line: "Um vídeo pronto para postar",
    steps: [
      "Toque na câmera para se filmar tocando. O som vem do microfone ou da interface que você escolheu em {phone.input.title}.",
      "Depois, em {phone.video.make}, escolha o formato, ponha textos na imagem e corte o começo e o fim.",
      {
        iphone: "Toque em {phone.export.share} para postar ou salvar em Fotos. O vídeo também fica no app Arquivos, na pasta Exports do Joshua+.",
        android: "Toque em {phone.export.share} para postar, ou escolha ali “Salvar neste celular”. Faça isso logo: o app apaga o vídeo depois de um dia.",
      },
    ],
  },
  lists: {
    title: "Listas",
    line: "O seu repertório, na ordem certa",
    steps: [
      "Toque em {phone.lists.new} e adicione as músicas: um repertório, um ensaio, o que você estuda.",
      "Arraste uma música pelos três traços para mudar a ordem.",
      "Em {phone.lists.play}, a lista começa pela primeira música. Com {playlist.auto} ligado, a lista segue sozinha, mesmo com a tela bloqueada.",
    ],
  },
  export: {
    title: "Exportar",
    line: "A sua mixagem fora do app",
    steps: [
      "Com a música aberta, toque em {export.audio}: o que você ouve, com a sua gravação, vira um arquivo só.",
      {
        iphone: "Compartilhe na hora ou pegue depois no app Arquivos, na pasta Exports do Joshua+.",
        android: "Compartilhe na hora, ou escolha ali “Salvar neste celular”: o app apaga o arquivo depois de um dia.",
      },
    ],
  },
  care: {
    title: "Dicas e problemas",
    line: "Permissões, interface, espaço",
    steps: [
      {
        iphone: "Não grava ou não filma? Abra os Ajustes do aparelho, escolha Joshua+ na lista de apps e ligue o microfone e a câmera.",
        android: "Não grava ou não filma? Nas configurações do aparelho, abra Apps, Joshua+ e Permissões, e permita o microfone e a câmera.",
      },
      "A sua interface não grava? Desconecte outros microfones USB, como o de uma webcam, conecte a interface de novo e confira a {phone.input.title}.",
      "A biblioteca mostra quantas músicas podem ficar separadas. Este botão, no fim da tela da música, abre vaga para outra: só os instrumentos são apagados.",
      {
        iphone: "Se você apagar o app, as músicas e gravações vão junto. Antes, copie a pasta do Joshua+ para outro lugar no app Arquivos.",
        android: "Se você desinstalar o app, as músicas e gravações vão junto. Antes, exporte o que quiser guardar.",
      },
    ],
  },
};
