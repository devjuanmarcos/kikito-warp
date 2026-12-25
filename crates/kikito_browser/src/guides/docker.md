# Docker

Consulta e opera os containers desta máquina. Se os containers fazem parte do projeto, prefira os ambientes (`kikito_guia({"topico":"ambientes"})`).

- **Achar o container:** `docker_ps({"filter":"api"})` procura no nome, na imagem e no projeto do Compose.
- **Por que caiu:** `docker_logs({"container":"api","tail":100})`. Com `contains`, vêm só as linhas com aquele texto.
- **Rodar algo dentro:** `docker_exec({"container":"db","command":["psql","-U","postgres","-c","select 1"]})`. O comando é uma lista. Para usar pipe ou `&&`, chame `["sh","-c","..."]`.
- **Iniciar, parar, reiniciar:** `docker_control({"container":"api","operation":"restart"})`.
- **Configuração:** `docker_inspect({"container":"api","path":"NetworkSettings.Ports"})` devolve só aquela parte. A saída completa pode trazer senhas das variáveis; não as repita.
- **Consumo:** `docker_stats({"container":"api"})`.
- **Remover:** `operation: "remove"` com `confirm: true`. Só containers parados; volumes ficam.

Para o resto (compose, build, pull, volumes, redes), use o `docker` no seu shell.

**Docker fechado:** o erro avisa. Peça ao usuário para abrir o Docker Desktop.
