use reqwest::Client;
use serde_json::Value;
use std::error::Error;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;
use futures::stream::{self, StreamExt};

// Estrutura limpa para guardar os alvos antes do ataque assíncrono
#[derive(Debug, Clone)]
struct MercadoAlvo {
    pergunta: String,
    token_id: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    println!("🚀 [SISTEMA] Iniciando Alpha Scanner V4 (Crawler Concorrente de Escala Industrial)...");
    
    // Client encapsulado em um Arc (Atomic Reference Counting) para ser compartilhado entre as threads com segurança de memória
    let client = Arc::new(
        Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .pool_idle_timeout(None) // Mantém as conexões TCP abertas (Keep-Alive) para ser brutalmente rápido
            .build()?
    );
        
    let start_time = Instant::now();
    let mut alvos = Vec::new();
    
    // FASE 1: O Arrastão (Paginação Massiva na Gamma API)
    println!("📡 FASE 1: Varrendo a Gamma API em busca de mercados vivos...");
    let limite_por_pagina = 100;
    let total_paginas = 5; // Vamos mapear os 500 mercados mais quentes da cauda longa

    for pagina in 0..total_paginas {
        let offset = pagina * limite_por_pagina;
        let gamma_url = format!("https://gamma-api.polymarket.com/events?limit={}&offset={}&active=true&closed=false", limite_por_pagina, offset);
        
        let gamma_resp = client.get(&gamma_url).send().await?;
        if !gamma_resp.status().is_success() { continue; }

        let data: Vec<Value> = gamma_resp.json().await.unwrap_or_default();
        
        for event in data {
            if let Some(markets) = event.get("markets").and_then(|m| m.as_array()) {
                for market in markets {
                    let accepting_orders = market.get("acceptingOrders").and_then(|a| a.as_bool()).unwrap_or(false);
                    let is_closed = market.get("closed").and_then(|c| c.as_bool()).unwrap_or(true);
                    
                    if !accepting_orders || is_closed { continue; }

                    let question = market.get("question").and_then(|q| q.as_str()).unwrap_or("").to_string();
                    
                    if let Some(token_ids_str) = market.get("clobTokenIds").and_then(|t| t.as_str()) {
                        if let Ok(token_ids) = serde_json::from_str::<Vec<String>>(token_ids_str) {
                            if let Some(token_id) = token_ids.first() {
                                alvos.push(MercadoAlvo {
                                    pergunta: question,
                                    token_id: token_id.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let qtd_alvos = alvos.len();
    println!("✅ FASE 1 Concluída. {} mercados em potencial mapeados em {:?}.", qtd_alvos, start_time.elapsed());
    
    if qtd_alvos == 0 {
        println!("❌ Nenhum mercado válido encontrado.");
        return Ok(());
    }

    println!("⚡ FASE 2: Ataque Assíncrono ao Livro de Ofertas (CLOB) com Rate Limiting...");
    println!("{:<55} | {:<10} | {:<10} | {:<15}", "MERCADO (LADO SIM)", "BID ($)", "ASK ($)", "SPREAD RAW ($)");
    println!("{:-<100}", "-");

    // O ESCUDO ANTI-BAN: Semáforo limitando a 20 conexões TCP simultâneas
    let concurrency_limit = 20;
    let semaforo = Arc::new(Semaphore::new(concurrency_limit));
    
    let mut ineficiencias_encontradas = 0;
    let fetch_start = Instant::now();

    // Criando a esteira de processamento assíncrono (Stream)
    let mut stream = stream::iter(alvos).map(|alvo| {
        let client_clone = Arc::clone(&client);
        let semaforo_clone = Arc::clone(&semaforo);
        
        // Spawnando uma Task leve do Tokio para cada mercado
        async move {
            // Pede permissão ao semáforo. Se já tiver 20 rodando, ele espera (sem travar a CPU principal).
            let _permit = semaforo_clone.acquire().await.unwrap();
            
            let clob_url = format!("https://clob.polymarket.com/book?token_id={}", alvo.token_id);
            
            if let Ok(clob_resp) = client_clone.get(&clob_url).send().await {
                if let Ok(book) = clob_resp.json::<Value>().await {
                    let best_bid = book.get("bids").and_then(|b| b.as_array()).and_then(|b| b.first())
                        .and_then(|b| b.get("price")).and_then(|p| p.as_str())
                        .unwrap_or("0").parse::<f64>().unwrap_or(0.0);

                    let best_ask = book.get("asks").and_then(|a| a.as_array()).and_then(|a| a.first())
                        .and_then(|a| a.get("price")).and_then(|p| p.as_str())
                        .unwrap_or("0").parse::<f64>().unwrap_or(0.0);

                    if best_bid > 0.0 && best_ask > 0.0 && best_ask > best_bid {
                        let spread = best_ask - best_bid;
                        
                        // O Nosso Alpha Range: Lucro bruto entre $0.01 e $0.40 centavos
                        if spread >= 0.01 && spread <= 0.40 {
                            let mut short_question = alvo.pergunta.chars().take(52).collect::<String>();
                            if alvo.pergunta.chars().count() > 52 { short_question.push_str("..."); }
                            
                            // Retorna a tupla se encontrou o Alpha
                            return Some((short_question, best_bid, best_ask, spread));
                        }
                    }
                }
            }
            None
        }
    }).buffer_unordered(concurrency_limit); // Mantém até 20 tasks ativas buscando os dados desordenadamente e brutalmente rápido

    // Coletando e imprimindo os resultados à medida que caem na rede
    while let Some(resultado) = stream.next().await {
        if let Some((pergunta, bid, ask, spread)) = resultado {
            println!("{:<55} | ${:<9.4} | ${:<9.4} | 💰 ${:.4}", pergunta, bid, ask, spread);
            ineficiencias_encontradas += 1;
        }
    }

    println!("{:-<100}", "-");
    println!("🔍 FASE 2 Concluída em {:?}. Oportunidades Reais encontradas: {}", fetch_start.elapsed(), ineficiencias_encontradas);
    
    Ok(())
}