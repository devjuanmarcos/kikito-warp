# Prova isolada de reconexão de ConPTY

Execute `python proof.py` em Windows com o pacote `pywinpty` instalado. O teste cria um shell descartável hospedado por outro processo, derruba um cliente e verifica que outro cliente executa comandos no mesmo shell. Os processos criados são encerrados ao final.

Isto é um protótipo local, não está integrado ao Kikito e não implementa autenticação, limites de memória, restauração da tela nem recuperação completa. Não deve ser usado como serviço de produção.
